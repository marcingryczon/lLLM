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
