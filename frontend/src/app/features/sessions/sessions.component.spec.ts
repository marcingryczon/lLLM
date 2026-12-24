import { describe, expect, it } from 'vitest';
import { render, waitFor } from '@testing-library/angular';
import { ROWS_PAGE, SessionsComponent } from './sessions.component';
import { TauriService } from '../../core/tauri.service';
import { AppState } from '../../core/app-state';
import { ContextMenuService } from '../../core/context-menu';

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
    const hasButton = Array.from(container.querySelectorAll('button, [role="button"]')).some((b) =>
      (b.textContent ?? '').includes('Nowa'),
    );
    expect(hasButton).toBe(true);
  });
});

import { screen } from '@testing-library/angular';
import { vi, afterEach } from 'vitest';
import { TestBed } from '@angular/core/testing';

function sessionsTauri() {
  const tauri = new TauriService();
  tauri.listSessions = () =>
    Promise.resolve([
      { id: 's1', title: 'Gemma: refactor SQL', createdAt: 1, updatedAt: 2, projectDir: null },
    ]);
  tauri.deleteSession = vi.fn((id: string) => Promise.resolve([id]));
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

  it('usunięcie rozmowy usuwa też jej podzadania — z listy i z paneli', async () => {
    const tauri = sessionsTauri();
    tauri.listSessions = () =>
      Promise.resolve([
        { id: 'a', title: 'Projekt', createdAt: 1, updatedAt: 3, projectDir: null },
        {
          id: 'b',
          title: 'Podzadanie: Analiza',
          createdAt: 2,
          updatedAt: 2,
          projectDir: null,
          parentId: 'a',
          parentCallId: 'c1',
        },
      ]);
    tauri.deleteSession = vi.fn(() => Promise.resolve(['a', 'b']));
    const state = new AppState();
    const forget = vi.spyOn(state, 'forgetSession');
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: state },
      ],
    });
    (await screen.findByRole('button', { name: /usuń sesję projekt/i })).click();
    const dialog = await screen.findByRole('dialog', { name: /usunąć sesję?/i });
    expect(dialog.textContent).toContain('razem z podzadaniem (1)');
    (await screen.findByRole('button', { name: /^usuń sesję$/i })).click();
    await waitFor(() => expect(screen.queryByText('Podzadanie: Analiza')).toBeNull());
    expect(screen.queryByText('Projekt')).toBeNull();
    expect(forget.mock.calls.map((c) => c[0])).toEqual(['a', 'b']);
  });

  it('usunięta sesja znika też z panelu obok, który ją pokazywał', async () => {
    const tauri = sessionsTauri();
    const state = new AppState();
    const forget = vi.spyOn(state, 'forgetSession');
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: state },
      ],
    });
    (await screen.findByRole('button', { name: /usuń sesję gemma: refactor sql/i })).click();
    (await screen.findByRole('button', { name: /^usuń sesję$/i })).click();
    await waitFor(() => expect(forget).toHaveBeenCalledWith('s1'));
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
    state.addSession({
      id: 'n1',
      title: 'Jak działa indeks',
      createdAt: 9,
      updatedAt: 9,
      projectDir: null,
    });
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
    await new Promise((r) => setTimeout(r, 50));
    expect(screen.queryByText('mojmjo')).toBeNull();
    expect(state.sessionId()).toBeNull();
  });

  it('ikony wiersza widać na wybranej rozmowie; kosz ma odstęp od prawej krawędzi, inne wiersze oddają miejsce tytułowi', async () => {
    const tauri = sessionsTauri();
    tauri.listSessions = () =>
      Promise.resolve([
        { id: 's1', title: 'Gemma: refactor SQL', createdAt: 1, updatedAt: 2, projectDir: null },
        { id: 's2', title: 'Przepis na pierogi', createdAt: 1, updatedAt: 1, projectDir: null },
      ]);
    const state = new AppState();
    state.setSessionId('s1');
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: state },
      ],
    });
    const trash = await screen.findByRole('button', { name: /usuń sesję gemma/i });
    await waitFor(() => expect(trash.closest('.item')!.classList).toContain('selected'));
    const row = trash.closest('.item')!.getBoundingClientRect();
    expect(row.right - trash.getBoundingClientRect().right).toBeGreaterThanOrEqual(6);
    const other = screen.getByRole('button', { name: /usuń sesję przepis/i });
    expect(
      other.closest('.row-actions')!.getBoundingClientRect().width,
      'collapsed, still in the accessibility tree',
    ).toBe(0);
  });

  it('przycisk „Szukaj w rozmowach…” (Ctrl K) otwiera okno szukania', async () => {
    const state = new AppState();
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: sessionsTauri() },
        { provide: AppState, useValue: state },
      ],
    });
    await screen.findByText('Gemma: refactor SQL');
    expect(screen.queryByRole('searchbox')).toBeNull();
    const button = screen.getByRole('button', { name: /szukaj w rozmowach/i });
    expect(button.textContent).toContain('Ctrl K');
    button.click();
    expect(state.searchOpen()).toBe(true);
  });

  it('sesja otwarta poza listą (okno szukania) jest na liście zaznaczona', async () => {
    const state = new AppState();
    const tauri = sessionsTauri();
    tauri.listSessions = () =>
      Promise.resolve([
        { id: 's1', title: 'Gemma: refactor SQL', createdAt: 1, updatedAt: 2, projectDir: null },
        { id: 's2', title: 'Przepis na pierogi', createdAt: 1, updatedAt: 3, projectDir: null },
      ]);
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: state },
      ],
    });
    await screen.findByText('Przepis na pierogi');
    state.setSessionId('s1');
    await waitFor(() =>
      expect(screen.getByText('Gemma: refactor SQL').closest('li')!.classList).toContain(
        'selected',
      ),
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
    const input = (await screen.findByRole('textbox', {
      name: /nazwa sesji/i,
    })) as HTMLInputElement;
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
    const input = (await screen.findByRole('textbox', {
      name: /nazwa sesji/i,
    })) as HTMLInputElement;
    input.value = 'xxx';
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    await waitFor(() => expect(screen.queryByRole('textbox', { name: /nazwa sesji/i })).toBeNull());
    expect(tauri.renameSession).not.toHaveBeenCalled();
    expect(screen.getByText('Gemma: refactor SQL')).toBeTruthy();
    await waitFor(() =>
      expect(document.activeElement, 'focus back on the row').toBe(
        screen.getByRole('button', { name: /^Gemma: refactor SQL/ }),
      ),
    );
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
    tauri.onSessionTitle = (cb) => {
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
        {
          id: 's1',
          title: 'Programistyczny żart o Halloween i bardzo długi tytuł sesji',
          createdAt: 1,
          updatedAt: 2,
          projectDir: null,
        },
      ]);
    const host = document.createElement('div');
    host.style.cssText = 'width:300px;height:400px;display:flex';
    document.body.appendChild(host);
    const state = new AppState();
    state.setSessionId('s1');
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: state },
      ],
    });
    const item = (await screen.findByText(/Programistyczny/)).closest('.item') as HTMLElement;
    await waitFor(() => expect(item.classList).toContain('selected'));
    host.appendChild(item.closest('.list')!.parentElement!);
    const list = item.closest('.list') as HTMLElement;
    const trash = screen.getByRole('button', { name: /usuń sesję/i });
    expect(list.scrollWidth).toBeLessThanOrEqual(list.clientWidth + 1);
    expect(trash.getBoundingClientRect().right).toBeLessThanOrEqual(
      item.getBoundingClientRect().right,
    );
    host.remove();
  });
});

describe('SessionsComponent — projekty', () => {
  it('pokazuje folder projektu przy sesji, a wybór sesji ustawia bieżący projekt', async () => {
    const tauri = sessionsTauri();
    tauri.listSessions = () =>
      Promise.resolve([
        {
          id: 's1',
          title: 'Z projektem',
          createdAt: 1,
          updatedAt: 3,
          projectDir: 'D:/Projekty/lLLM',
        },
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
    state.patchSession('s1', { projectDir: 'C:/Kod/sklep' });
    expect(await screen.findByText('sklep')).toBeTruthy();
  });
});

describe('model i tryb per sesja, gałęzie', () => {
  it('wybór sesji przełącza model i tryb agenta na zapisane w sesji; gałąź ma ikonę', async () => {
    const tauri = new TauriService();
    tauri.listSessions = () =>
      Promise.resolve([
        {
          id: 's1',
          title: 'Indeksy',
          createdAt: 1,
          updatedAt: 2,
          projectDir: null,
          model: 'gemma-4-12b',
          agent: false,
        },
        {
          id: 's2',
          title: 'Indeksy · branch',
          createdAt: 1,
          updatedAt: 3,
          projectDir: null,
          forked: true,
        },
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
    screen.getByText('Indeksy · branch').click();
    await waitFor(() => expect(state.sessionId()).toBe('s2'));
    expect(state.model()).toBe('gemma-4-12b');
    expect(state.sessionAgent()).toBeNull();
    expect(screen.getByLabelText('Gałąź rozmowy')).toBeTruthy();
    state.patchSession('s1', { agent: true });
    await new Promise((res) => setTimeout(res, 20)); // the sidebar applies the patch on its next render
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
  state.sessionsReload.update((n) => n + 1);
  await waitFor(() => expect(container.textContent).toContain('Z importu'));
});

it('podzadanie stoi pod rozmową, która je zleciła: wcięcie, ikona i „pracuje…” w trakcie', async () => {
  const tauri = sessionsTauri();
  tauri.listSessions = () =>
    Promise.resolve([
      {
        id: 'b',
        title: 'Podzadanie: testy',
        createdAt: 1,
        updatedAt: 40,
        projectDir: null,
        parentId: 'a',
        parentCallId: 'c1',
      },
      { id: 'x', title: 'Inna', createdAt: 1, updatedAt: 30, projectDir: null },
      { id: 'a', title: 'Refaktor', createdAt: 1, updatedAt: 20, projectDir: null },
    ]);
  const state = new AppState();
  state.subtasks.set({
    b: {
      sessionId: 'a',
      callId: 'c1',
      childId: 'b',
      title: 'Podzadanie: testy',
      status: 'running',
      step: 2,
      tool: 'read_file',
    },
  });
  const { container } = await render(SessionsComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await screen.findByText('Refaktor');
  const rows = Array.from(container.querySelectorAll<HTMLElement>('li.item'));
  expect(rows.map((r) => r.querySelector('.title-text')?.textContent?.trim())).toEqual([
    'Inna',
    'Refaktor',
    'Podzadanie: testy',
  ]);
  expect(rows[2].classList).toContain('subtask');
  expect(rows[2].querySelector('[aria-label="Podzadanie"]')).toBeTruthy();
  expect(rows[2].querySelector('.busy-dot')?.getAttribute('aria-label')).toBe('pracuje…');
  state.subtasks.set({ b: { ...state.subtasks()['b'], status: 'done' } });
  await waitFor(() => expect(rows[2].querySelector('.busy-dot')).toBeNull());
});

it('rozmowa, w której model odpowiada (choćby w tle), ma w wierszu „odpowiada…”', async () => {
  const tauri = sessionsTauri();
  tauri.listSessions = () =>
    Promise.resolve([
      { id: 'a', title: 'Pierwsza', createdAt: 1, updatedAt: 20, projectDir: null },
      { id: 'b', title: 'Druga', createdAt: 1, updatedAt: 10, projectDir: null },
    ]);
  const state = new AppState();
  state.setReplying('b', true);
  const { container } = await render(SessionsComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await screen.findByText('Druga');
  const rows = Array.from(container.querySelectorAll<HTMLElement>('li.item'));
  expect(rows[0].querySelector('.busy-dot')).toBeNull();
  expect(rows[0].classList).not.toContain('busy');
  // Wskaźnik stoi przy tytule (nie ucina go wielokropek linii meta) i ma nazwę dla czytnika ekranu.
  const dot = rows[1].querySelector('.title-text .busy-dot');
  expect(dot?.getAttribute('aria-label')).toBe('odpowiada…');
  expect(rows[1].classList).toContain('busy');
  expect(rows[1].querySelector('.time')?.textContent).not.toContain('odpowiada…');
  state.setReplying('b', false);
  await waitFor(() => expect(rows[1].querySelector('.busy-dot')).toBeNull());
  expect(rows[1].classList).not.toContain('busy');
});

describe('lista sesji z klawiatury', () => {
  function threeSessions() {
    const tauri = sessionsTauri();
    tauri.listSessions = () =>
      Promise.resolve([
        { id: 's1', title: 'Pierwsza', createdAt: 1, updatedAt: 30, projectDir: null },
        { id: 's2', title: 'Druga', createdAt: 1, updatedAt: 20, projectDir: null },
        { id: 's3', title: 'Trzecia', createdAt: 1, updatedAt: 10, projectDir: null },
      ]);
    return tauri;
  }
  const press = (key: string) =>
    document.activeElement!.dispatchEvent(
      new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }),
    );
  const title = (name: string) => screen.getByRole('button', { name: new RegExp(`^${name}`) });

  it('jeden przystanek Tab; strzałki, Home/End chodzą po rozmowach, → / ← po przyciskach wiersza', async () => {
    const state = new AppState();
    state.setSessionId('s2');
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: threeSessions() },
        { provide: AppState, useValue: state },
      ],
    });
    await screen.findByText('Trzecia');
    await waitFor(() =>
      expect(title('Druga').tabIndex, 'the open conversation is the tab stop').toBe(0),
    );
    expect([title('Pierwsza'), title('Trzecia')].map((b) => b.tabIndex)).toEqual([-1, -1]);
    const rowButtons = screen.getAllByRole('button', { name: /sesję/i });
    expect(
      rowButtons.every((b) => b.tabIndex === -1),
      'export/delete only via → ←',
    ).toBe(true);

    title('Druga').focus();
    press('ArrowDown');
    expect(document.activeElement).toBe(title('Trzecia'));
    press('ArrowDown');
    expect(document.activeElement, 'stops at the end').toBe(title('Trzecia'));
    press('Home');
    expect(document.activeElement).toBe(title('Pierwsza'));
    await waitFor(() => expect(title('Pierwsza').tabIndex, 'the tab stop follows focus').toBe(0));
    press('End');
    expect(document.activeElement).toBe(title('Trzecia'));
    press('ArrowUp');
    expect(document.activeElement).toBe(title('Druga'));

    press('ArrowRight');
    expect(document.activeElement).toBe(
      screen.getByRole('button', { name: 'Otwórz obok sesję Druga' }),
    );
    press('ArrowRight');
    expect(document.activeElement).toBe(
      screen.getByRole('button', { name: 'Przypnij sesję Druga' }),
    );
    press('ArrowRight');
    expect(document.activeElement).toBe(
      screen.getByRole('button', { name: 'Eksportuj sesję Druga' }),
    );
    press('ArrowRight');
    expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Usuń sesję Druga' }));
    press('ArrowLeft');
    press('ArrowLeft');
    press('ArrowLeft');
    press('ArrowLeft');
    expect(document.activeElement).toBe(title('Druga'));
    press('ArrowRight');
    press('ArrowDown');
    expect(document.activeElement, 'up/down from a row button go to the next title').toBe(
      title('Trzecia'),
    );
  });

  it('„Otwórz obok”: ikona, Ctrl+klik w tytuł albo klawisz O otwiera rozmowę w panelu obok', async () => {
    const state = new AppState();
    const beside = vi.spyOn(state, 'openBeside').mockImplementation(() => {});
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: threeSessions() },
        { provide: AppState, useValue: state },
      ],
    });
    await screen.findByText('Trzecia');
    screen.getByRole('button', { name: 'Otwórz obok sesję Druga' }).click();
    expect(beside).toHaveBeenLastCalledWith(expect.objectContaining({ id: 's2' }));
    title('Trzecia').dispatchEvent(new MouseEvent('click', { ctrlKey: true, bubbles: true }));
    expect(beside).toHaveBeenLastCalledWith(expect.objectContaining({ id: 's3' }));
    title('Pierwsza').focus();
    press('o');
    expect(beside).toHaveBeenLastCalledWith(expect.objectContaining({ id: 's1' }));
    expect(beside).toHaveBeenCalledTimes(3);
  });

  it('wiersz rozmowy da się przeciągnąć na okno czatu (stan wie, co jest przeciągane)', async () => {
    const state = new AppState();
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: threeSessions() },
        { provide: AppState, useValue: state },
      ],
    });
    await screen.findByText('Trzecia');
    const row = screen.getByText('Druga').closest('button')!;
    expect(row.getAttribute('draggable')).toBe('true');
    const data = new DataTransfer();
    row.dispatchEvent(new DragEvent('dragstart', { dataTransfer: data, bubbles: true }));
    expect(state.draggedSession()).toBe('s2');
    expect(data.getData('text/plain')).toBe('Druga');
    row.dispatchEvent(new DragEvent('dragend', { bubbles: true }));
    expect(state.draggedSession()).toBeNull();
  });

  it('„Otwórz obok” przy rozmowie już otwartej jest przygaszone z wyjaśnieniem', async () => {
    const state = new AppState();
    state.setSessionId('s2');
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: threeSessions() },
        { provide: AppState, useValue: state },
      ],
    });
    await screen.findByText('Trzecia');
    const open = screen.getByRole('button', { name: 'Otwórz obok sesję Druga' });
    expect(open.getAttribute('aria-disabled')).toBe('true');
    expect(open.title).toBe('Ta rozmowa jest już otwarta');
    const other = screen.getByRole('button', { name: 'Otwórz obok sesję Trzecia' });
    expect(other.getAttribute('aria-disabled')).toBeNull();
  });

  it('przypinanie: ikona albo klawisz P przenosi rozmowę do „Przypięte” i z powrotem; fokus zostaje na niej', async () => {
    const tauri = threeSessions();
    tauri.setSessionPinned = vi.fn((_id: string, on: boolean) => Promise.resolve(on ? 500 : 0));
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: new AppState() },
      ],
    });
    await screen.findByText('Trzecia');
    const groupOf = (name: string) =>
      title(name).closest('[role=group]')!.getAttribute('aria-label');
    expect(screen.queryByRole('group', { name: 'Przypięte' })).toBeNull();
    expect(groupOf('Trzecia')).toBe('Starsze');

    screen.getByRole('button', { name: 'Przypnij sesję Trzecia' }).click();
    await waitFor(() => expect(groupOf('Trzecia')).toBe('Przypięte'));
    expect(tauri.setSessionPinned).toHaveBeenCalledWith('s3', true);
    const groups = screen.getAllByRole('group').map((g) => g.getAttribute('aria-label'));
    expect(groups).toEqual(['Przypięte', 'Starsze']);
    expect(screen.getByRole('button', { name: 'Odepnij sesję Trzecia' })).toBeTruthy();
    // the list order follows the groups: the pinned one is first for the arrow keys too
    title('Trzecia').focus();
    press('ArrowDown');
    expect(document.activeElement).toBe(title('Pierwsza'));

    press('p');
    await waitFor(() => expect(groupOf('Pierwsza')).toBe('Przypięte'));
    expect(tauri.setSessionPinned).toHaveBeenLastCalledWith('s1', true);
    await waitFor(() =>
      expect(document.activeElement, 'focus follows the moved row').toBe(title('Pierwsza')),
    );
    press('p');
    await waitFor(() => expect(groupOf('Pierwsza')).toBe('Starsze'));
    expect(tauri.setSessionPinned).toHaveBeenLastCalledWith('s1', false);
  });

  it('Delete pyta o usunięcie; po usunięciu fokus przechodzi na sąsiednią rozmowę, po anulowaniu wraca', async () => {
    const tauri = threeSessions();
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: new AppState() },
      ],
    });
    await screen.findByText('Trzecia');
    title('Druga').focus();
    press('Delete');
    const dialog = await screen.findByRole('dialog', { name: /usunąć sesję\?/i });
    expect(dialog.textContent).toContain('„Druga”');
    screen.getByRole('button', { name: /anuluj/i }).click();
    await waitFor(() => expect(document.activeElement).toBe(title('Druga')));

    press('Delete');
    (await screen.findByRole('button', { name: /^usuń sesję$/i })).click();
    await waitFor(() => expect(tauri.deleteSession).toHaveBeenCalledWith('s2'));
    await waitFor(() => expect(document.activeElement).toBe(title('Trzecia')));
  });
});

describe('menu pod prawym klikiem na sesji', () => {
  it('ma akcje wiersza; otwartej sesji nie otwiera obok; „Usuń…” pyta', async () => {
    const tauri = sessionsTauri();
    const opened: string[] = [];
    tauri.openFolder = (dir) => {
      opened.push(dir);
      return Promise.resolve();
    };
    tauri.listSessions = () =>
      Promise.resolve([
        { id: 's1', title: 'Pierwsza', createdAt: 1, updatedAt: 3, projectDir: 'D:/repo' },
        { id: 's2', title: 'Druga', createdAt: 1, updatedAt: 2, projectDir: null },
      ]);
    const state = new AppState();
    state.setSessionId('s1');
    const { fixture } = await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: state },
      ],
    });
    const menu = fixture.debugElement.injector.get(ContextMenuService);
    const open = async (title: string) => {
      const row = (await screen.findByText(title)).closest('li')!;
      row
        .querySelector('.title')!
        .dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true }));
      return menu.menu()!.entries.filter((e) => e !== null);
    };
    const first = await open('Pierwsza');
    expect(first.map((e) => e.label)).toEqual([
      'Otwórz',
      'Otwórz obok',
      'Zmień nazwę',
      'Przypnij',
      'Eksportuj do Markdown',
      'Otwórz folder projektu',
      'Usuń…',
    ]);
    expect(first[1].disabled).toBe(true);
    menu.close(first[5]);
    expect(opened).toEqual(['D:/repo']);
    const second = await open('Druga');
    expect(second.map((e) => e.label)).not.toContain('Otwórz folder projektu');
    expect(second[1].disabled).toBe(false);
    menu.close(second.at(-1));
    expect(await screen.findByRole('dialog', { name: /usunąć sesję/i })).toBeTruthy();
    expect(tauri.deleteSession).not.toHaveBeenCalled();
  });
});

describe('długa lista rozmów', () => {
  const many = (n: number) => {
    const tauri = new TauriService();
    const list = Array.from({ length: n }, (_, i) => ({
      id: `s${i}`,
      title: `Rozmowa ${i}`,
      createdAt: 1,
      updatedAt: 10_000_000 - i,
      projectDir: null,
    }));
    tauri.listSessions = () => Promise.resolve(list);
    return tauri;
  };
  const rows = (root: HTMLElement) => root.querySelectorAll('.list li.item').length;

  it('rysuje najpierw część rozmów, a kolejne przy przewijaniu w dół', async () => {
    const { fixture } = await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: many(500) },
        { provide: AppState, useValue: new AppState() },
      ],
    });
    const host = fixture.nativeElement as HTMLElement;
    host.style.height = '400px';
    await screen.findByText('Rozmowa 0');
    expect(rows(host)).toBe(ROWS_PAGE);
    const list = host.querySelector<HTMLElement>('.list')!;
    list.scrollTop = list.scrollHeight;
    list.dispatchEvent(new Event('scroll'));
    await waitFor(() => expect(rows(host)).toBe(2 * ROWS_PAGE));
  });

  it('End i strzałki docierają do rozmów jeszcze nienarysowanych', async () => {
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: many(250) },
        { provide: AppState, useValue: new AppState() },
      ],
    });
    (await screen.findByRole('button', { name: /^Rozmowa 0/ })).focus();
    document.activeElement!.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'End', bubbles: true, cancelable: true }),
    );
    await waitFor(() =>
      expect(document.activeElement).toBe(screen.getByRole('button', { name: /^Rozmowa 249/ })),
    );
  });

  it('rozmowa otwarta z okna szukania jest narysowana i zaznaczona, choć leży daleko', async () => {
    const state = new AppState();
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: many(400) },
        { provide: AppState, useValue: state },
      ],
    });
    await screen.findByText('Rozmowa 0');
    state.setSessionId('s350');
    const row = await screen.findByRole('button', { name: /^Rozmowa 350/ });
    await waitFor(() => expect(row.closest('li')!.classList).toContain('selected'));
  });
});

describe('błąd odczytu listy rozmów', () => {
  it('pokazuje komunikat z ponowieniem, a po ponowieniu listę', async () => {
    const tauri = sessionsTauri();
    let fail = true;
    const list = tauri.listSessions;
    tauri.listSessions = () => (fail ? Promise.reject('baza zajęta') : list());
    await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: new AppState() },
      ],
    });
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('Nie udało się odczytać listy rozmów');
    fail = false;
    screen.getByRole('button', { name: 'Spróbuj ponownie' }).click();
    expect(await screen.findByText('Gemma: refactor SQL')).toBeTruthy();
    expect(screen.queryByRole('alert')).toBeNull();
  });
});

describe('zwijanie wątków pod rozmową', () => {
  async function list(state = new AppState()) {
    const tauri = new TauriService();
    const row = (id: string, title: string, updatedAt: number, parentId?: string) => ({
      id,
      title,
      createdAt: 1,
      updatedAt,
      projectDir: null,
      parentId,
    });
    tauri.listSessions = () =>
      Promise.resolve([
        row('p', 'Główna rozmowa', 10),
        row('a', 'Wątek pierwszy', 9, 'p'),
        row('b', 'Wątek drugi', 8, 'p'),
        row('x', 'Inna rozmowa', 7),
      ]);
    const view = await render(SessionsComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: state },
      ],
    });
    await screen.findByText('Wątek pierwszy');
    return view;
  }
  const rowTitle = (name: string) => screen.getByText(name).closest('button')!;
  const key = (el: HTMLElement, k: string) =>
    el.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true }));

  afterEach(() => localStorage.removeItem('lllm.collapsedSessions'));

  it('przycisk przy rozmowie chowa jej wątki, pokazuje ich liczbę i pamięta to', async () => {
    const view = await list();
    screen.getByRole('button', { name: 'Zwiń wątki: Główna rozmowa' }).click();
    await waitFor(() => expect(screen.queryByText('Wątek pierwszy')).toBeNull());
    expect(screen.queryByText('Wątek drugi')).toBeNull();
    expect(screen.getByText('Inna rozmowa')).toBeTruthy();
    expect(rowTitle('Główna rozmowa').textContent).toContain('2 wątki');
    // only a conversation with threads has the button
    expect(screen.queryByRole('button', { name: /wątki: Inna rozmowa/ })).toBeNull();
    expect(JSON.parse(localStorage.getItem('lllm.collapsedSessions')!)).toEqual(['p']);

    view.fixture.destroy();
    TestBed.resetTestingModule();
    document.body.innerHTML = '';
    await expect(list()).rejects.toThrow(); // still folded in a new window
    screen.getByRole('button', { name: 'Rozwiń wątki: Główna rozmowa' }).click();
    expect(await screen.findByText('Wątek pierwszy')).toBeTruthy();
  }, 10_000);

  it('z klawiatury: ← zwija, → rozwija, a z wątku ← wraca do rozmowy', async () => {
    await list();
    const child = rowTitle('Wątek drugi');
    child.focus();
    key(child, 'ArrowLeft');
    const parent = rowTitle('Główna rozmowa');
    expect(document.activeElement).toBe(parent);
    key(parent, 'ArrowLeft');
    await waitFor(() => expect(screen.queryByText('Wątek drugi')).toBeNull());
    key(parent, 'ArrowRight');
    expect(await screen.findByText('Wątek drugi')).toBeTruthy();
    expect(document.activeElement).toBe(rowTitle('Główna rozmowa'));
  });

  it('otwarcie ukrytego wątku rozwija rozmowę; praca w wątku widać na zwiniętej', async () => {
    const state = new AppState();
    await list(state);
    screen.getByRole('button', { name: 'Zwiń wątki: Główna rozmowa' }).click();
    state.setReplying('a', true);
    await waitFor(() =>
      expect(rowTitle('Główna rozmowa').querySelector('.busy-dot')).not.toBeNull(),
    );
    state.setSessionId('b');
    expect(await screen.findByText('Wątek drugi')).toBeTruthy();
  });
});
