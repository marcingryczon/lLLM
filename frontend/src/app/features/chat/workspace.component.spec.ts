import { expect, test } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { WorkspaceComponent } from './workspace.component';
import { AppState, createRootState } from '../../core/app-state';
import { TauriService } from '../../core/tauri.service';
import type { Session } from '../../core/types';

const session = (id: string, title = id): Session => ({ id, title, createdAt: 1, updatedAt: 1, projectDir: null, model: 'm-' + id });

function tauriMock() {
  const tauri = new TauriService();
  const off = () => Promise.resolve(() => {});
  tauri.getMessages = () => Promise.resolve([]);
  tauri.sessionSummary = () => Promise.resolve(null);
  tauri.sessionProcesses = () => Promise.resolve([]);
  tauri.onChunk = off;
  tauri.onDone = off;
  tauri.onReasoning = off;
  tauri.onAgentTool = off;
  tauri.onAgentNotice = off;
  tauri.onError = off;
  tauri.onAgentSteered = off;
  return tauri;
}

async function setup(state: AppState) {
  return render(WorkspaceComponent, {
    providers: [{ provide: AppState, useValue: state }, { provide: TauriService, useValue: tauriMock() }],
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
  expect(panes.map(p => p.querySelector('.pane-title')?.textContent?.trim())).toEqual(['Refactor SQL', 'Backup bazy']);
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

test('separator: role=separator z wartością; ← → zmieniają szerokości, przeciąganie myszą też', async () => {
  const state = createRootState();
  state.openSession(session('a'));
  state.openBeside(session('b'));
  const { fixture } = await setup(state);
  (fixture.nativeElement as HTMLElement).style.cssText = 'display:flex;width:1000px;height:400px';
  const sep = await screen.findByRole('separator', { name: 'Zmień szerokość paneli' });
  expect(sep.getAttribute('aria-valuenow')).toBe('50');
  expect(sep.getAttribute('aria-orientation')).toBe('vertical');
  sep.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
  expect(state.paneSizes()[0]).toBeCloseTo(0.55);
  await waitFor(() => expect(sep.getAttribute('aria-valuenow')).toBe('55'));
  sep.dispatchEvent(new PointerEvent('pointerdown', { clientX: 550, pointerId: 1, bubbles: true }));
  sep.dispatchEvent(new PointerEvent('pointermove', { clientX: 450, pointerId: 1, bubbles: true }));
  sep.dispatchEvent(new PointerEvent('pointerup', { clientX: 450, pointerId: 1, bubbles: true }));
  expect(state.paneSizes()[0]).toBeCloseTo(0.45, 1);
});

test('każdy panel ma własny stan rozmowy (osobne pole wiadomości i sesja)', async () => {
  const state = createRootState();
  state.openSession(session('a'));
  state.openBeside(session('b'));
  await setup(state);
  await waitFor(() => expect(screen.getAllByPlaceholderText(/napisz/i).length).toBe(2));
  expect(state.panes().map(p => p.sessionId())).toEqual(['a', 'b']);
});
