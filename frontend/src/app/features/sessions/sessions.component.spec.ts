import { describe, expect, it } from 'vitest';
import { render, waitFor } from '@testing-library/angular';
import { SessionsComponent } from './sessions.component';
import { TauriService } from '../../core/tauri.service';
import { AppState } from '../../core/app-state';

describe('SessionsComponent', () => {
  it('renders sidebar with a new-session button', async () => {
    const tauri = new TauriService();
    tauri.listSessions = () =>
      Promise.resolve([
        {
          id: 's1',
          title: 'Moja sesja',
          createdAt: 1,
          updatedAt: 2,
        },
      ]);
    tauri.createSession = () =>
      Promise.resolve({ id: 's2', title: 'x', createdAt: 3, updatedAt: 3 });

    const { container } = await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: new AppState() },
      ],
    });

    // ngOnInit loads sessions asynchronously — wait for the list to render.
    await waitFor(() => expect(container.textContent).toContain('Moja sesja'));
    // Mockup: the sidebar carries a "SESJE" section header.
    expect(container.querySelector('.sidebar-head')).not.toBeNull();
    const hasButton = Array.from(
      container.querySelectorAll('button, [role="button"]'),
    ).some((b) => (b.textContent ?? '').includes('Nowa'));
    expect(hasButton).toBe(true);
  });
});

import { screen } from '@testing-library/angular';
import { vi } from 'vitest';

function sessionsTauri() {
  const tauri = new TauriService();
  tauri.listSessions = () =>
    Promise.resolve([{ id: 's1', title: 'Gemma: refactor SQL', createdAt: 1, updatedAt: 2 }]);
  tauri.deleteSession = vi.fn(() => Promise.resolve());
  return tauri;
}

describe('usuwanie sesji', () => {
  it('kosz otwiera modal; „Anuluj” i Esc nic nie usuwają, „Usuń sesję” usuwa', async () => {
    const tauri = sessionsTauri();
    const state = new AppState();
    state.setSessionId('s1');
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: state },
      ],
    });
    (await screen.findByRole('button', { name: /usuń sesję gemma: refactor sql/i })).click();
    const dialog = await screen.findByRole('dialog', { name: /usunąć sesję\?/i });
    expect(dialog.textContent).toContain('„Gemma: refactor SQL”');

    screen.getByRole('button', { name: /anuluj/i }).click();
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(tauri.deleteSession).not.toHaveBeenCalled();

    screen.getByRole('button', { name: /usuń sesję gemma: refactor sql/i }).click();
    await screen.findByRole('dialog');
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(tauri.deleteSession).not.toHaveBeenCalled();

    screen.getByRole('button', { name: /usuń sesję gemma: refactor sql/i }).click();
    (await screen.findByRole('button', { name: /^usuń sesję$/i })).click();
    await waitFor(() => expect(tauri.deleteSession).toHaveBeenCalledWith('s1'));
    await waitFor(() => expect(screen.queryByText('Gemma: refactor SQL')).toBeNull());
    expect(state.sessionId()).toBeNull();
  });

  it('sesja utworzona przez czat pojawia się na liście jako wybrana', async () => {
    const tauri = sessionsTauri();
    const state = new AppState();
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: state },
      ],
    });
    await screen.findByText('Gemma: refactor SQL');
    state.addSession({ id: 'n1', title: 'Jak działa indeks', createdAt: 9, updatedAt: 9 });
    const item = (await screen.findByText('Jak działa indeks')).closest('.item');
    expect(item?.classList.contains('selected')).toBe(true);
  });

  it('usunięta sesja utworzona przez czat nie wraca na listę', async () => {
    const tauri = sessionsTauri();
    const state = new AppState();
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: state },
      ],
    });
    await screen.findByText('Gemma: refactor SQL');
    state.addSession({ id: 'n1', title: 'mojmjo', createdAt: 9, updatedAt: 9 });
    state.setSessionId('n1');
    (await screen.findByRole('button', { name: /usuń sesję mojmjo/i })).click();
    (await screen.findByRole('button', { name: /^usuń sesję$/i })).click();
    await waitFor(() => expect(tauri.deleteSession).toHaveBeenCalledWith('n1'));
    await new Promise(r => setTimeout(r, 50));
    expect(screen.queryByText('mojmjo')).toBeNull();
    expect(state.sessionId()).toBeNull();
  });

  it('kosz ma odstęp od prawej krawędzi wiersza (nie przykleja się do ramki)', async () => {
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: sessionsTauri() },
        { provide: AppState, useValue: new AppState() },
      ],
    });
    const trash = await screen.findByRole('button', { name: /usuń sesję gemma/i });
    expect(parseFloat(getComputedStyle(trash).marginRight)).toBeGreaterThanOrEqual(6);
  });
});
