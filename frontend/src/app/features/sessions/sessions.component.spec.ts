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
          projectDir: null,
        },
      ]);
    tauri.createSession = () =>
      Promise.resolve({ id: 's2', title: 'x', createdAt: 3, updatedAt: 3, projectDir: null });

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
    Promise.resolve([{ id: 's1', title: 'Gemma: refactor SQL', createdAt: 1, updatedAt: 2, projectDir: null }]);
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
    state.addSession({ id: 'n1', title: 'Jak działa indeks', createdAt: 9, updatedAt: 9, projectDir: null });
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
    state.addSession({ id: 'n1', title: 'mojmjo', createdAt: 9, updatedAt: 9, projectDir: null });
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

  it('pole szukania zawęża listę sesji', async () => {
    const tauri = sessionsTauri();
    tauri.listSessions = () =>
      Promise.resolve([
        { id: 's1', title: 'Gemma: refactor SQL', createdAt: 1, updatedAt: 2, projectDir: null },
        { id: 's2', title: 'Przepis na pierogi', createdAt: 1, updatedAt: 3, projectDir: null },
      ]);
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: new AppState() },
      ],
    });
    await screen.findByText('Przepis na pierogi');
    const search = screen.getByRole('searchbox', { name: /szukaj sesji/i }) as HTMLInputElement;
    search.value = 'sql';
    search.dispatchEvent(new Event('input'));
    await waitFor(() => expect(screen.queryByText('Przepis na pierogi')).toBeNull());
    expect(screen.getByText('Gemma: refactor SQL')).toBeTruthy();
  });

  it('Ctrl+K (sygnał focusSearch) ustawia fokus na polu szukania', async () => {
    const state = new AppState();
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: sessionsTauri() },
        { provide: AppState, useValue: state },
      ],
    });
    await screen.findByText('Gemma: refactor SQL');
    state.requestSearchFocus();
    await waitFor(() =>
      expect(document.activeElement).toBe(screen.getByRole('searchbox', { name: /szukaj sesji/i })),
    );
  });

  it('dwuklik na tytule pozwala zmienić nazwę (Enter zapisuje)', async () => {
    const tauri = sessionsTauri();
    tauri.renameSession = vi.fn(() => Promise.resolve());
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: new AppState() },
      ],
    });
    const title = await screen.findByText('Gemma: refactor SQL');
    title.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
    const input = (await screen.findByRole('textbox', { name: /nazwa sesji/i })) as HTMLInputElement;
    input.value = 'Nowa nazwa';
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    await waitFor(() => expect(tauri.renameSession).toHaveBeenCalledWith('s1', 'Nowa nazwa'));
    expect(await screen.findByText('Nowa nazwa')).toBeTruthy();
  });

  it('Esc w polu nazwy anuluje zmianę', async () => {
    const tauri = sessionsTauri();
    tauri.renameSession = vi.fn(() => Promise.resolve());
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: new AppState() },
      ],
    });
    const title = await screen.findByText('Gemma: refactor SQL');
    title.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
    const input = (await screen.findByRole('textbox', { name: /nazwa sesji/i })) as HTMLInputElement;
    input.value = 'xxx';
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    await waitFor(() => expect(screen.queryByRole('textbox', { name: /nazwa sesji/i })).toBeNull());
    expect(tauri.renameSession).not.toHaveBeenCalled();
    expect(screen.getByText('Gemma: refactor SQL')).toBeTruthy();
  });
});

describe('SessionsComponent — szukanie w treści', () => {
  it('znajduje sesję po treści wiadomości', async () => {
    const tauri = sessionsTauri();
    tauri.listSessions = () =>
      Promise.resolve([
        { id: 's1', title: 'Gemma: refactor SQL', createdAt: 1, updatedAt: 2, projectDir: null },
        { id: 's2', title: 'Przepis na pierogi', createdAt: 1, updatedAt: 3, projectDir: null },
      ]);
    tauri.searchSessions = vi.fn((q: string) =>
      Promise.resolve(
        q === 'farsz' ? [{ sessionId: 's2', messageId: 42, before: '…a potem ', matched: 'FARSZ', after: ' z ziemniaków…', count: 3 }] : [],
      ),
    );
    const state = new AppState();
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: state },
      ],
    });
    await screen.findByText('Przepis na pierogi');
    const search = screen.getByRole('searchbox', { name: /szukaj sesji/i }) as HTMLInputElement;
    search.value = 'farsz';
    search.dispatchEvent(new Event('input'));
    await waitFor(() => expect(screen.queryByText('Gemma: refactor SQL')).toBeNull());
    expect(await screen.findByText('Przepis na pierogi')).toBeTruthy();
    expect(tauri.searchSessions).toHaveBeenCalledWith('farsz');

    // where it matched: an excerpt with the match marked, and how many messages match
    const mark = await screen.findByText('FARSZ');
    expect(mark.tagName).toBe('MARK');
    expect(mark.parentElement!.textContent).toBe('…a potem FARSZ z ziemniaków…');
    expect(screen.getByText(/3 wiadomości/)).toBeTruthy();

    // opening it goes to that message
    screen.getByRole('button', { name: /^Przepis na pierogi/ }).click();
    await waitFor(() => expect(state.sessionId()).toBe('s2'));
    expect(state.focusMessage()).toEqual({ sessionId: 's2', messageId: 42 });
  });
});

describe('SessionsComponent — eksport', () => {
  it('eksportuje sesję do Markdown i pokazuje, gdzie zapisano', async () => {
    const tauri = sessionsTauri();
    tauri.exportSession = vi.fn(() => Promise.resolve('C:/Users/x/Downloads/lLLM-Gemma.md'));
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: new AppState() },
      ],
    });
    (await screen.findByRole('button', { name: /eksportuj sesję gemma/i })).click();
    expect((await screen.findByRole('status')).textContent).toContain('lLLM-Gemma.md');
    expect(tauri.exportSession).toHaveBeenCalledWith('s1');
  });
});

describe('SessionsComponent — tytuł od modelu', () => {
  it('zdarzenie session/title podmienia tytuł na liście', async () => {
    const tauri = sessionsTauri();
    let emit: ((p: { sessionId: string; title: string }) => void) | null = null;
    tauri.onSessionTitle = cb => {
      emit = cb;
      return Promise.resolve(() => {});
    };
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: new AppState() },
      ],
    });
    await screen.findByText('Gemma: refactor SQL');
    await waitFor(() => expect(emit).not.toBeNull());
    emit!({ sessionId: 's1', title: 'Refaktoryzacja zapytań' });
    expect(await screen.findByText('Refaktoryzacja zapytań')).toBeTruthy();
  });
});

describe('SessionsComponent — układ wiersza', () => {
  it('długi tytuł z ikonami eksportu i kosza mieści się w wierszu (bez poziomego przewijania)', async () => {
    const tauri = sessionsTauri();
    tauri.listSessions = () =>
      Promise.resolve([
        { id: 's1', title: 'Programistyczny żart o Halloween i bardzo długi tytuł sesji', createdAt: 1, updatedAt: 2, projectDir: null },
      ]);
    const host = document.createElement('div');
    host.style.cssText = 'width:300px;height:400px;display:flex';
    document.body.appendChild(host);
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: new AppState() },
      ],
    });
    const item = (await screen.findByText(/Programistyczny/)).closest('.item') as HTMLElement;
    host.appendChild(item.closest('.list')!.parentElement!);
    const list = item.closest('.list') as HTMLElement;
    const trash = screen.getByRole('button', { name: /usuń sesję/i });
    expect(list.scrollWidth).toBeLessThanOrEqual(list.clientWidth + 1);
    expect(trash.getBoundingClientRect().right).toBeLessThanOrEqual(item.getBoundingClientRect().right);
    host.remove();
  });
});

describe('SessionsComponent — projekty', () => {
  it('pokazuje folder projektu przy sesji, a wybór sesji ustawia bieżący projekt', async () => {
    const tauri = sessionsTauri();
    tauri.listSessions = () =>
      Promise.resolve([
        { id: 's1', title: 'Z projektem', createdAt: 1, updatedAt: 3, projectDir: 'D:/Projekty/lLLM' },
        { id: 's2', title: 'Bez projektu', createdAt: 1, updatedAt: 2, projectDir: null },
      ]);
    const state = new AppState();
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: state },
      ],
    });
    const item = (await screen.findByText('Z projektem')).closest('.item') as HTMLElement;
    expect(item.textContent).toContain('lLLM');
    (await screen.findByText('Z projektem')).click();
    await waitFor(() => expect(state.project()).toBe('D:/Projekty/lLLM'));
    (await screen.findByText('Bez projektu')).click();
    await waitFor(() => expect(state.project()).toBeNull());
  });

  it('zmiana projektu z czatu odświeża wiersz sesji', async () => {
    const tauri = sessionsTauri();
    const state = new AppState();
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: state },
      ],
    });
    await screen.findByText('Gemma: refactor SQL');
    state.projectChanged.set({ sessionId: 's1', dir: 'C:/Kod/sklep' });
    expect(await screen.findByText('sklep')).toBeTruthy();
  });
});

describe('model i tryb per sesja, gałęzie', () => {
  it('wybór sesji przełącza model i tryb agenta na zapisane w sesji; gałąź ma ikonę', async () => {
    const tauri = new TauriService();
    tauri.listSessions = () =>
      Promise.resolve([
        { id: 's1', title: 'Indeksy', createdAt: 1, updatedAt: 2, projectDir: null, model: 'gemma-4-12b', agent: false },
        { id: 's2', title: 'Indeksy · gałąź', createdAt: 1, updatedAt: 3, projectDir: null },
      ]);
    const state = new AppState();
    state.setModel('qwen');
    state.sessionAgent.set(true);
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: state },
      ],
    });
    (await screen.findByText('Indeksy')).click();
    await waitFor(() => expect(state.model()).toBe('gemma-4-12b'));
    expect(state.sessionAgent()).toBe(false);
    screen.getByText('Indeksy · gałąź').click();
    await waitFor(() => expect(state.sessionId()).toBe('s2'));
    expect(state.model()).toBe('gemma-4-12b');
    expect(state.sessionAgent()).toBeNull();
    expect(screen.getByLabelText('Gałąź rozmowy')).toBeTruthy();
    state.patchSession('s1', { agent: true });
    await new Promise(res => setTimeout(res, 20)); // the sidebar applies the patch on its next render
    screen.getByText('Indeksy').click();
    await waitFor(() => expect(state.sessionAgent()).toBe(true));
  });
});

it('po imporcie (AppState.sessionsReload) lista rozmów wczytuje się na nowo', async () => {
  const tauri = new TauriService();
  let list = [{ id: 's1', title: 'Stara', createdAt: 1, updatedAt: 2, projectDir: null }];
  tauri.listSessions = vi.fn(() => Promise.resolve(list));
  const state = new AppState();
  const { container } = await render(SessionsComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await waitFor(() => expect(container.textContent).toContain('Stara'));
  list = [...list, { id: 's2', title: 'Z importu', createdAt: 3, updatedAt: 3, projectDir: null }];
  state.sessionsReload.update(n => n + 1);
  await waitFor(() => expect(container.textContent).toContain('Z importu'));
});
