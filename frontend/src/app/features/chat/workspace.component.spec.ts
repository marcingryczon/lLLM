import { expect, test } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { WorkspaceComponent } from './workspace.component';
import { AppState, createRootState } from '../../core/app-state';
import { TauriService } from '../../core/tauri.service';
import type { Session } from '../../core/types';

const session = (id: string, title = id): Session => ({
  id,
  title,
  createdAt: 1,
  updatedAt: 1,
  projectDir: null,
  model: 'm-' + id,
});

function tauriMock() {
  const tauri = new TauriService();
  const off = () => Promise.resolve(() => {});
  tauri.getMessages = () => Promise.resolve([]);
  tauri.sessionSummary = () => Promise.resolve(null);
  tauri.sessionProcesses = () => Promise.resolve([]);
  tauri.projectKit = () => Promise.resolve([]);
  tauri.knowledgeBases = () => Promise.resolve([]);
  tauri.projectCheck = () => Promise.resolve({ command: '', enabled: false, suggestions: [] });
  tauri.gitBranches = () => Promise.resolve(null);
  tauri.onChunk = off;
  tauri.onDone = off;
  tauri.onReasoning = off;
  tauri.onUsage = off;
  tauri.onAgentTool = off;
  tauri.onAgentNotice = off;
  tauri.onError = off;
  tauri.onAgentSteered = off;
  return tauri;
}

async function setup(state: AppState) {
  return render(WorkspaceComponent, {
    providers: [
      { provide: AppState, useValue: state },
      { provide: TauriService, useValue: tauriMock() },
    ],
  });
}

test('jeden panel: sam czat, bez nagłówka i separatora', async () => {
  const state = createRootState();
  state.openSession(session('a'));
  await setup(state);
  await waitFor(() => expect(document.querySelectorAll('app-chat').length).toBe(1));
  expect(document.querySelector('.pane-head')).toBeNull();
  expect(screen.queryByRole('separator')).toBeNull();
});

test('dwa panele obok siebie: nagłówki z tytułem i modelem, aktywny oznaczony, ✕ zamyka', async () => {
  const state = createRootState();
  state.sessionList.set([session('a', 'Refactor SQL'), session('b', 'Backup bazy')]);
  state.openSession(session('a'));
  state.openBeside(session('b'));
  await setup(state);
  await waitFor(() => expect(document.querySelectorAll('app-chat').length).toBe(2));
  const panes = Array.from(document.querySelectorAll<HTMLElement>('.pane'));
  expect(panes.map((p) => p.querySelector('.pane-title')?.textContent?.trim())).toEqual([
    'Refactor SQL',
    'Backup bazy',
  ]);
  expect(panes[1].querySelector('.pane-model')?.textContent).toContain('m-b');
  expect(panes[1].classList).toContain('focused');
  expect(panes[1].getAttribute('aria-label')).toBe('Panel 2: Backup bazy');
  // a click anywhere in a pane makes it the active one
  panes[0].dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
  expect(state.focusedIndex()).toBe(0);
  screen.getByRole('button', { name: 'Zamknij panel: Backup bazy' }).click();
  await waitFor(() => expect(document.querySelectorAll('app-chat').length).toBe(1));
  expect(state.sessionId()).toBe('a');
});

test('separatory: pionowy między połowami, poziomy między ćwiartkami; ← → / ↑ ↓ i mysz', async () => {
  const state = createRootState();
  state.openSession(session('a'));
  state.openBeside(session('b'));
  state.openBeside(session('c'));
  const { fixture } = await setup(state);
  (fixture.nativeElement as HTMLElement).style.cssText =
    'display:block;position:relative;width:1000px;height:400px';
  const [vertical, horizontal] = await screen.findAllByRole('separator');
  expect(vertical.getAttribute('aria-orientation')).toBe('vertical');
  expect(vertical.getAttribute('aria-label')).toBe('Zmień szerokość paneli');
  expect(horizontal.getAttribute('aria-orientation')).toBe('horizontal');
  expect(horizontal.getAttribute('aria-label')).toBe('Zmień wysokość paneli');
  expect(vertical.getAttribute('aria-valuenow')).toBe('50');
  vertical.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
  expect(state.separators()[0].ratio).toBeCloseTo(0.55);
  await waitFor(() => expect(vertical.getAttribute('aria-valuenow')).toBe('55'));
  horizontal.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowUp', bubbles: true }));
  expect(state.separators()[1].ratio).toBeCloseTo(0.45);
  vertical.dispatchEvent(
    new PointerEvent('pointerdown', { clientX: 550, clientY: 100, pointerId: 1, bubbles: true }),
  );
  vertical.dispatchEvent(
    new PointerEvent('pointermove', { clientX: 450, clientY: 100, pointerId: 1, bubbles: true }),
  );
  vertical.dispatchEvent(
    new PointerEvent('pointerup', { clientX: 450, clientY: 100, pointerId: 1, bubbles: true }),
  );
  expect(state.separators()[0].ratio).toBeCloseTo(0.45, 1);
  horizontal.dispatchEvent(
    new PointerEvent('pointerdown', { clientX: 700, clientY: 180, pointerId: 2, bubbles: true }),
  );
  horizontal.dispatchEvent(
    new PointerEvent('pointermove', { clientX: 700, clientY: 260, pointerId: 2, bubbles: true }),
  );
  expect(state.separators()[1].ratio).toBeCloseTo(0.65, 1);
});

test('rozmowa przeciągnięta z listy: krawędź panelu pokazuje połowę i dzieli go, środek otwiera w nim', async () => {
  const state = createRootState();
  state.sessionList.set([
    session('a', 'Refactor SQL'),
    session('b', 'Backup bazy'),
    session('c', 'Testy'),
  ]);
  state.openSession(session('a'));
  const { fixture } = await setup(state);
  (fixture.nativeElement as HTMLElement).style.cssText =
    'display:block;position:relative;width:1000px;height:400px';
  await waitFor(() => expect(document.querySelectorAll('app-chat').length).toBe(1));
  expect(document.querySelector('.drop-layer')).toBeNull();
  state.draggedSession.set('b');
  fixture.detectChanges();
  const layer = await waitFor(() => document.querySelector<HTMLElement>('.drop-layer')!);
  const box = layer.getBoundingClientRect();
  const drag = (type: string, fx: number, fy: number) =>
    layer.dispatchEvent(
      new DragEvent(type, {
        clientX: box.left + box.width * fx,
        clientY: box.top + box.height * fy,
        bubbles: true,
        cancelable: true,
      }),
    );
  drag('dragover', 0.95, 0.5);
  await waitFor(() => expect(layer.querySelector('.drop-zone')?.classList).toContain('right'));
  expect(layer.textContent).toContain('Upuść tutaj — prawa połowa panelu');
  drag('drop', 0.95, 0.5);
  expect(state.panes().map((p) => p.sessionId())).toEqual(['a', 'b']);
  expect(state.draggedSession()).toBeNull();
  await waitFor(() => expect(document.querySelectorAll('app-chat').length).toBe(2));

  state.draggedSession.set('c');
  fixture.detectChanges();
  const layers = await waitFor(() => {
    const all = document.querySelectorAll<HTMLElement>('.drop-layer');
    expect(all.length).toBe(2);
    return all;
  });
  const first = layers[0].getBoundingClientRect();
  layers[0].dispatchEvent(
    new DragEvent('dragover', {
      clientX: first.left + first.width / 2,
      clientY: first.top + first.height / 2,
      bubbles: true,
      cancelable: true,
    }),
  );
  await waitFor(() => expect(layers[0].textContent).toContain('Otwórz w tym panelu'));
  layers[0].dispatchEvent(
    new DragEvent('drop', {
      clientX: first.left + first.width / 2,
      clientY: first.top + first.height / 2,
      bubbles: true,
      cancelable: true,
    }),
  );
  expect(state.panes().map((p) => p.sessionId())).toEqual(['c', 'b']);
});

test('każdy panel ma własny stan rozmowy (osobne pole wiadomości i sesja)', async () => {
  const state = createRootState();
  state.openSession(session('a'));
  state.openBeside(session('b'));
  await setup(state);
  await waitFor(() => expect(screen.getAllByPlaceholderText(/napisz/i).length).toBe(2));
  expect(state.panes().map((p) => p.sessionId())).toEqual(['a', 'b']);
});
