import { afterEach, expect, test, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { TauriService } from '../../core/tauri.service';
import { AppState } from '../../core/app-state';
import { AgentToolPayload, AppSettings, Message, StreamDonePayload } from '../../core/types';
import { ChatComponent, isAtBottom } from './chat.component';
import { ConnectionModel } from '../../core/connection.model';

function mockTauri() {
  const calls: { sessionId: string; message: string; model: string }[] = [];
  const handlers = {
    chunk: null as null | ((p: { sessionId: string; delta: string }) => void),
    done: null as null | ((p: StreamDonePayload) => void),
    reasoning: null as null | ((p: { sessionId: string; delta: string }) => void),
    tool: null as null | ((p: AgentToolPayload) => void),
    notice: null as null | ((p: { sessionId: string; message: string }) => void),
    err: null as null | ((p: { sessionId: string; message: string }) => void),
  };
  const cancels: string[] = [];
  const decisions: [string, string, string][] = [];
  const agentCalls: { sessionId: string; message: string; model: string }[] = [];
  const tauri = new TauriService();
  tauri.getMessages = () => Promise.resolve([] as Message[]);
  tauri.resolveToolCall = (sessionId: string, callId: string, decision: string) => {
    decisions.push([sessionId, callId, decision]);
    return Promise.resolve(true);
  };
  tauri.cancelChat = (sessionId: string) => {
    cancels.push(sessionId);
    return Promise.resolve(true);
  };
  tauri.chatStream = (req: { sessionId: string; message: string; model: string }) => {
    calls.push(req);
    return Promise.resolve();
  };
  tauri.onChunk = cb => { handlers.chunk = cb; return Promise.resolve(() => {}); };
  tauri.onDone = cb => { handlers.done = cb; return Promise.resolve(() => {}); };
  tauri.onReasoning = cb => { handlers.reasoning = cb; return Promise.resolve(() => {}); };
  tauri.onAgentTool = cb => { handlers.tool = cb; return Promise.resolve(() => {}); };
  tauri.onAgentNotice = cb => { handlers.notice = cb; return Promise.resolve(() => {}); };
  tauri.chatAgent = (req: { sessionId: string; message: string; model: string }) => {
    agentCalls.push(req);
    return Promise.resolve();
  };
  tauri.onError = cb => { handlers.err = cb; return Promise.resolve(() => {}); };
  return { tauri, calls, handlers, cancels, agentCalls, decisions };
}

function makeState(init: { sessionId: string | null; model?: string; agent?: boolean }) {
  const st = new AppState();
  if (init.agent !== undefined) st.setSettings({ agentEnabled: init.agent } as AppSettings);
  if (init.sessionId) st.setSessionId(init.sessionId);
  if (init.model) st.setModel(init.model);
  return st;
}

function msg(id: number, role: string, content: string): Message {
  return { id, role, content, toolCalls: null, toolCallId: null, toolName: null, isError: 0, timestamp: id, cancelled: false, reasoning: null, reasoningMs: null, model: null };
}

async function typeAndSend(fixture: unknown, text: string): Promise<void> {
  const input = (await screen.findByPlaceholderText(/napi/i)) as HTMLTextAreaElement;
  input.value = text;
  input.dispatchEvent(new Event('input'));
  const button = (await screen.findByRole('button', { name: /wyślij/i })) as HTMLButtonElement;
  button.click();
}

test('brak zaznaczonej sesji — podpowiedź o wyborze, kompozyter widoczny ale zablokowany', async () => {
  const { tauri } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: null }) },
    ],
  });
  expect(await screen.findByText(/wybierz sesję/i)).toBeTruthy();
  const form = document.querySelector('form.chat-composer');
  expect(form).not.toBeNull();
  const send = form?.querySelector('button.chat-send') as HTMLButtonElement;
  expect(send).not.toBeNull();
  expect(send.disabled).toBe(true);
});

test('wczytuje i renderuje historię zaznaczonej sesji, w tym markdown', async () => {
  const { tauri } = mockTauri();
  tauri.getMessages = () =>
    Promise.resolve([
      msg(1, 'user', 'Powiedz coś'),
      msg(2, 'assistant', 'Oto **ważna** odpowiedź.'),
    ]);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'gemma-4-12b' }) },
    ],
  });
  expect(await screen.findByText('Powiedz coś')).toBeTruthy();
  expect(await screen.findByText('ważna')).toBeTruthy();
  expect(document.querySelector('.msg-assistant strong')).toBeTruthy();
});

test('dymki pokazują polskie etykiety ról (UŻYTKOWNIK / ASYSTENT)', async () => {
  const { tauri, handlers } = mockTauri();
  const state = makeState({ sessionId: 's1', model: 'qwen' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await typeAndSend(document as unknown, 'Witaj, świecie');

  const userLabel = (await screen.findByText('Witaj, świecie')).closest('.msg')?.querySelector('.msg-role');
  expect(userLabel?.textContent?.trim().toUpperCase()).toBe('UŻYTKOWNIK');

  handlers.chunk?.({ sessionId: 's1', delta: 'Odpowiedź' });
  await screen.findByText('Odpowiedź');
  // the live reply is labelled with the model that writes it
  const live = document.querySelector('.msg-assistant.live .msg-role');
  expect(live?.textContent?.trim()).toBe('qwen');
});

test('nie wysyła pustej wiadomości', async () => {
  const { tauri, calls } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'gemma-4-12b' }) },
    ],
  });
  const button = (await screen.findByRole('button', { name: /wyślij/i })) as HTMLButtonElement;
  expect(button.disabled).toBe(true);
  expect(calls.length).toBe(0);
});

test('po zaznaczeniu sesji wczytuje historię; kompozyter pozostaje w układzie', async () => {
  const { tauri } = mockTauri();
  tauri.getMessages = () => Promise.resolve([msg(1, 'user', 'Poprzednie pytanie')]);
  const state = makeState({ sessionId: null, model: 'gemma-4-12b' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  // Mockup: kompozyter cały czas widoczny, tylko bez sesji nie można wysyłać.
  expect(document.querySelector('form.chat-composer')).toBeTruthy();
  state.setSessionId('s1');
  await screen.findByText('Poprzednie pytanie');
  expect(document.querySelector('form.chat-composer')).toBeTruthy();
});

test('wysyła wiadomość i przekazuje ją do TauriService', async () => {
  const { tauri, calls } = mockTauri();
  const fixture = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'gemma-4-12b' }) },
    ],
  });
  await typeAndSend(fixture, 'Cześć, co umiesz?');
  expect(await screen.findByText('Cześć, co umiesz?')).toBeTruthy();
  expect(calls).toEqual([{ sessionId: 's1', message: 'Cześć, co umiesz?', model: 'gemma-4-12b' }]);
  expect((screen.getByPlaceholderText(/napi/i) as HTMLTextAreaElement).value).toBe('');
  expect(document.querySelector('.chat-typing')).toBeTruthy();
});

test('streame chunki w dymku na żywo, done je finalizuje', async () => {
  const { tauri, handlers } = mockTauri();
  const fixture = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen' }) },
    ],
  });
  await typeAndSend(fixture, 'Pytanie testowe');

  handlers.chunk?.({ sessionId: 's1', delta: 'Pierwszy fragment.' });
  expect(await screen.findByText(/pierwszy fragment/i)).toBeTruthy();
  expect(document.querySelector('.msg-assistant.live')).toBeTruthy();

  handlers.done?.({ sessionId: 's1', fullText: 'Pierwszy fragment. Pełna odpowiedź.', cancelled: false, reasoning: null, reasoningMs: null });
  expect(await screen.findByText(/pełna odpowiedź/i)).toBeTruthy();
  expect(document.querySelector('.msg-assistant.live')).toBeNull();
});

test('błąd potoku pokazuje się w banerze z błędem', async () => {
  const { tauri, handlers } = mockTauri();
  const fixture = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen' }) },
    ],
  });
  await typeAndSend(fixture, 'To się nie powiedzie');

  handlers.err?.({ sessionId: 's1', message: 'Model zwrócił błąd 500' });
  expect(await screen.findByText(/model zwrócił błąd 500/i)).toBeTruthy();
  expect(document.querySelector('.chat-error')).toBeTruthy();
});

test('markdown renderowany w dymku na żywo', async () => {
  const { tauri, handlers } = mockTauri();
  const fixture = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen' }) },
    ],
  });
  await typeAndSend(fixture, 'sformatuj');

  handlers.chunk?.({ sessionId: 's1', delta: 'Ważne **tłuste**' });
  expect(await screen.findByText('tłuste')).toBeTruthy();
  expect(document.querySelector('.msg-assistant.live strong')).toBeTruthy();
});

test('podczas odpowiedzi „Wyślij” zamienia się w „Zatrzymaj”, które przerywa sesję', async () => {
  const { tauri, handlers, cancels } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen' }) },
    ],
  });
  await typeAndSend(document as unknown, 'Długie pytanie');
  const stop = (await screen.findByRole('button', { name: /zatrzymaj/i })) as HTMLButtonElement;
  expect(screen.queryByRole('button', { name: /wyślij/i })).toBeNull();

  stop.click();
  expect(cancels).toEqual(['s1']);

  handlers.done?.({ sessionId: 's1', fullText: 'Częś', cancelled: true, reasoning: null, reasoningMs: null });
  expect(await screen.findByRole('button', { name: /wyślij/i })).toBeTruthy();
  expect(await screen.findByText(/przerwano/i)).toBeTruthy();
});

test('Esc przerywa trwającą odpowiedź, a bez odpowiedzi nic nie robi', async () => {
  const { tauri, cancels } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen' }) },
    ],
  });
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
  expect(cancels).toEqual([]);

  await typeAndSend(document as unknown, 'Pytanie');
  await screen.findByRole('button', { name: /zatrzymaj/i });
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
  expect(cancels).toEqual(['s1']);
});

test('przerwana wiadomość z historii ma etykietę „przerwano”', async () => {
  const { tauri } = mockTauri();
  tauri.getMessages = () =>
    Promise.resolve([msg(1, 'user', 'Pytanie'), { ...msg(2, 'assistant', 'Urwana'), cancelled: true }]);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen' }) },
    ],
  });
  const bubble = (await screen.findByText('Urwana')).closest('.msg');
  expect(bubble?.querySelector('.msg-flag')?.textContent).toMatch(/przerwano/i);
});

test('ignoruje fragmenty i zakończenia odpowiedzi z innej sesji', async () => {
  const { tauri, handlers } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen' }) },
    ],
  });
  await typeAndSend(document as unknown, 'Pytanie');
  handlers.chunk?.({ sessionId: 's2', delta: 'obca treść' });
  handlers.done?.({ sessionId: 's2', fullText: 'obca treść', cancelled: false, reasoning: null, reasoningMs: null });
  handlers.chunk?.({ sessionId: 's1', delta: 'moja odpowiedź' });
  expect(await screen.findByText('moja odpowiedź')).toBeTruthy();
  expect(screen.queryByText('obca treść')).toBeNull();
  // odpowiedź s1 nadal trwa — zakończenie s2 jej nie zamknęło
  expect(screen.getByRole('button', { name: /zatrzymaj/i })).toBeTruthy();
});

test('bez sesji i bez połączenia pokazuje kartę „Brak połączenia” z ponownym sprawdzeniem', async () => {
  const { tauri } = mockTauri();
  let calls = 0;
  tauri.testConnection = () => {
    calls++;
    return Promise.resolve({
      ok: false,
      message: 'http://localhost:5000/v1 odpowiada 401 — serwer wymaga poprawnego klucza API.',
      models: [],
      status: 401,
      latencyMs: null,
    });
  };
  const connection = new ConnectionModel(tauri);
  await connection.check();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: null }) },
      { provide: ConnectionModel, useValue: connection },
    ],
  });
  expect(await screen.findByText(/brak połączenia z modelem/i)).toBeTruthy();
  expect(screen.getByText(/wymaga poprawnego klucza/i)).toBeTruthy();
  expect(screen.getByRole('button', { name: /otwórz ustawienia/i })).toBeTruthy();
  (await screen.findByRole('button', { name: /sprawdź ponownie/i })).click();
  await waitFor(() => expect(calls).toBe(2));
});

test('rozumowanie pokazuje się na żywo, a po odpowiedzi zostaje zwinięte przy wiadomości', async () => {
  const { tauri, handlers } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen' }) },
    ],
  });
  await typeAndSend(document as unknown, 'Pytanie');
  handlers.reasoning?.({ sessionId: 's1', delta: 'Sprawdzam plan.' });
  expect(await screen.findByText('Sprawdzam plan.')).toBeTruthy();
  expect(screen.getByRole('button', { name: /rozumowanie…/i })).toBeTruthy();

  handlers.chunk?.({ sessionId: 's1', delta: 'Odpowiedź' });
  handlers.done?.({ sessionId: 's1', fullText: 'Odpowiedź', cancelled: false, reasoning: 'Sprawdzam plan.', reasoningMs: 6200 });
  const toggle = await screen.findByRole('button', { name: /rozumowanie · 6,2 s/i });
  expect(toggle.getAttribute('aria-expanded')).toBe('false');
  expect(screen.queryByText('Sprawdzam plan.')).toBeNull();
});

test('rozumowanie zapisane w historii da się rozwinąć', async () => {
  const { tauri } = mockTauri();
  tauri.getMessages = () =>
    Promise.resolve([
      msg(1, 'user', 'Pytanie'),
      { ...msg(2, 'assistant', 'Wynik'), reasoning: 'Najpierw indeks.', reasoningMs: 1500 },
    ]);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen' }) },
    ],
  });
  (await screen.findByRole('button', { name: /rozumowanie · 1,5 s/i })).click();
  expect(await screen.findByText('Najpierw indeks.')).toBeTruthy();
});

test('w trybie agenta wiadomość idzie do chatAgent, a nie do zwykłego czatu', async () => {
  const { tauri, calls, agentCalls } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen', agent: true }) },
    ],
  });
  await typeAndSend(document as unknown, 'Sprawdź plik');
  expect(agentCalls.map(c => c.message)).toEqual(['Sprawdź plik']);
  expect(calls).toEqual([]);
});

test('agent na żywo: karty narzędzi i krok, po zakończeniu historia z kartami', async () => {
  const { tauri, handlers } = mockTauri();
  let loads = 0;
  const assistantCall = {
    ...msg(2, 'assistant', ''),
    toolCalls: JSON.stringify([{ id: 'c1', type: 'function', function: { name: 'read_file', arguments: '{"path":"a.sql"}' } }]),
  };
  const toolResult = { ...msg(3, 'tool', 'SELECT 1;'), toolCallId: 'c1', toolName: 'read_file' };
  tauri.getMessages = () => {
    loads++;
    return Promise.resolve(
      loads === 1 ? [] : [msg(1, 'user', 'Sprawdź plik'), assistantCall, toolResult, msg(4, 'assistant', 'Plik ma jedno zapytanie.')],
    );
  };
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen', agent: true }) },
    ],
  });
  await typeAndSend(document as unknown, 'Sprawdź plik');
  const base = { sessionId: 's1', callId: 'c1', name: 'read_file', arguments: '{"path":"a.sql"}', reason: null, step: 1, maxSteps: 8 };
  handlers.tool?.({ ...base, status: 'running', output: null, durationMs: null });
  expect(await screen.findByText(/w toku/i)).toBeTruthy();
  expect(screen.getByText(/krok 1\/8/i)).toBeTruthy();
  handlers.tool?.({ ...base, status: 'done', output: 'SELECT 1;', durationMs: 4 });
  expect(await screen.findByText(/wykonano · 4 ms/i)).toBeTruthy();

  handlers.done?.({ sessionId: 's1', fullText: 'Plik ma jedno zapytanie.', cancelled: false, reasoning: null, reasoningMs: null });
  expect(await screen.findByText('Plik ma jedno zapytanie.')).toBeTruthy();
  expect(loads).toBe(2);
  // karta z historii: argumenty z tool_calls asystenta, wynik z wiadomości tool
  expect(screen.getByText(/"path":"a.sql"/)).toBeTruthy();
  expect(screen.getByText('SELECT 1;')).toBeTruthy();
  expect(screen.queryByText(/krok 1\/8/i)).toBeNull();
});

test('zgoda na narzędzie z karty trafia do backendu', async () => {
  const { tauri, handlers, decisions } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen', agent: true }) },
    ],
  });
  await typeAndSend(document as unknown, 'Przeczytaj win.ini');
  handlers.tool?.({
    sessionId: 's1', callId: 'c7', name: 'read_file', arguments: '{"path":"C:\\\\Windows\\\\win.ini"}',
    status: 'pending', reason: 'Ścieżka spoza dozwolonych katalogów', output: null, durationMs: null, step: 1, maxSteps: 8,
  });
  (await screen.findByRole('button', { name: /^zezwól$/i })).click();
  expect(decisions).toEqual([['s1', 'c7', 'allow']]);
});

test('problem z serwerem MCP pokazuje się jako ostrzeżenie w odpowiedzi', async () => {
  const { tauri, handlers } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen', agent: true }) },
    ],
  });
  await typeAndSend(document as unknown, 'Pytanie');
  handlers.notice?.({ sessionId: 's1', message: 'MCP — „fs”: nie odpowiedział na initialize' });
  handlers.notice?.({ sessionId: 's2', message: 'obce ostrzeżenie' });
  expect(await screen.findByText(/nie odpowiedział na initialize/)).toBeTruthy();
  expect(screen.queryByText('obce ostrzeżenie')).toBeNull();
});

test('odpowiedzi z historii są podpisane nazwą modelu, który je napisał', async () => {
  const { tauri } = mockTauri();
  tauri.getMessages = () =>
    Promise.resolve([
      msg(1, 'user', 'Pytanie'),
      { ...msg(2, 'assistant', 'Odpowiedź Gemmy'), model: 'google/gemma-4-12b-qat' },
      msg(3, 'assistant', 'Stara odpowiedź bez zapisanego modelu'),
    ]);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen/qwen3.8-27b' }) },
    ],
  });
  const gemma = (await screen.findByText('Odpowiedź Gemmy')).closest('.msg');
  expect(gemma?.querySelector('.msg-role')?.textContent?.trim()).toBe('google/gemma-4-12b-qat');
  const old = screen.getByText('Stara odpowiedź bez zapisanego modelu').closest('.msg');
  expect(old?.querySelector('.msg-role')?.textContent?.trim()).toBe('Asystent');
});

test('bez sesji pierwsza wiadomość tworzy sesję z tytułem z treści i od razu ją wysyła', async () => {
  const { tauri, calls } = mockTauri();
  const created: string[] = [];
  tauri.createSession = (title: string) => {
    created.push(title);
    return Promise.resolve({ id: 'nowa', title, createdAt: 5, updatedAt: 5 });
  };
  const state = makeState({ sessionId: null, model: 'qwen' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  const long = 'Rozpocznij z tego nową sesję i opisz dokładnie, jak działa indeks złożony w SQL';
  const input = (await screen.findByPlaceholderText(/napi/i)) as HTMLTextAreaElement;
  input.value = long;
  input.dispatchEvent(new Event('input'));
  const send = (await screen.findByRole('button', { name: /wyślij/i })) as HTMLButtonElement;
  expect(send.disabled).toBe(false);
  send.click();
  await waitFor(() => expect(calls).toEqual([{ sessionId: 'nowa', message: long, model: 'qwen' }]));
  expect(created[0].length).toBeLessThanOrEqual(41);
  expect(created[0].startsWith('Rozpocznij z tego nową sesję')).toBe(true);
  expect(state.sessionId()).toBe('nowa');
  expect(state.newSession()?.id).toBe('nowa');
  expect(await screen.findByText(long)).toBeTruthy();
});

test('pusty stan zajmuje cały obszar czatu (bez pustej listy wiadomości nad nim)', async () => {
  const { tauri } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: null }) },
    ],
  });
  await screen.findByText(/nowa rozmowa z lokalnym modelem/i);
  expect(document.querySelector('.chat-feed')).toBeNull();
});

test('isAtBottom: dół listy z niewielkim zapasem', () => {
  expect(isAtBottom({ scrollTop: 1500, scrollHeight: 2000, clientHeight: 500 })).toBe(true);
  expect(isAtBottom({ scrollTop: 1460, scrollHeight: 2000, clientHeight: 500 })).toBe(true);
  expect(isAtBottom({ scrollTop: 1000, scrollHeight: 2000, clientHeight: 500 })).toBe(false);
  expect(isAtBottom({ scrollTop: 0, scrollHeight: 300, clientHeight: 500 })).toBe(true);
});

/** Pretends the feed is scrolled to `scrollTop` within 2000 px of content in a 500 px view. */
function scrollFeedTo(feed: HTMLElement, scrollTop: number): void {
  Object.defineProperty(feed, 'scrollHeight', { configurable: true, value: 2000 });
  Object.defineProperty(feed, 'clientHeight', { configurable: true, value: 500 });
  Object.defineProperty(feed, 'scrollTop', { configurable: true, value: scrollTop, writable: true });
  feed.dispatchEvent(new Event('scroll'));
}

afterEach(() => vi.restoreAllMocks());

test('nowa treść przewija czat na dół, gdy użytkownik jest na dole', async () => {
  const { tauri, handlers } = mockTauri();
  const fixture = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen' }) },
    ],
  });
  await typeAndSend(fixture, 'Pytanie');
  const feed = document.querySelector('.chat-feed') as HTMLElement;
  scrollFeedTo(feed, 1500);
  const scrollTo = vi.fn();
  feed.scrollTo = scrollTo;
  // the reply makes the content taller than the current scroll position
  Object.defineProperty(feed, 'scrollHeight', { configurable: true, value: 2400 });
  handlers.chunk?.({ sessionId: 's1', delta: 'Długa odpowiedź' });
  await screen.findByText(/długa odpowiedź/i);
  await waitFor(() => expect(scrollTo).toHaveBeenCalled());
});

test('po przewinięciu w górę czat nie skacze na dół; nowa wiadomość użytkownika znowu przewija', async () => {
  const { tauri, handlers } = mockTauri();
  const fixture = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen' }) },
    ],
  });
  await typeAndSend(fixture, 'Pytanie');
  const feed = document.querySelector('.chat-feed') as HTMLElement;
  scrollFeedTo(feed, 200);
  const scrollTo = vi.fn();
  feed.scrollTo = scrollTo;
  // the reply makes the content taller than the current scroll position
  Object.defineProperty(feed, 'scrollHeight', { configurable: true, value: 2400 });
  handlers.chunk?.({ sessionId: 's1', delta: 'Czytam starsze' });
  await screen.findByText(/czytam starsze/i);
  await new Promise(r => setTimeout(r, 50));
  expect(scrollTo).not.toHaveBeenCalled();

  handlers.done?.({ sessionId: 's1', fullText: 'Czytam starsze', cancelled: false, reasoning: null, reasoningMs: null });
  await typeAndSend(fixture, 'Kolejne pytanie');
  await waitFor(() => expect(scrollTo).toHaveBeenCalled());
});

const ANSWER = 'Program w Javie:\n\n```java\nSystem.out.println("Hello");\n```\n\nGotowe.';

async function renderAnswer() {
  const { tauri } = mockTauri();
  tauri.getMessages = () =>
    Promise.resolve([msg(1, 'user', 'Hello world w Javie'), msg(2, 'assistant', ANSWER)]);
  const writeText = vi.fn((_: string) => Promise.resolve());
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen' }) },
    ],
  });
  await screen.findByText('Gotowe.');
  return writeText;
}

test('blok kodu ma przycisk „Kopiuj kod”, który kopiuje sam kod', async () => {
  const writeText = await renderAnswer();
  const copy = await screen.findByRole('button', { name: 'Kopiuj kod' });
  copy.click();
  expect(writeText).toHaveBeenCalledWith('System.out.println("Hello");');
  await waitFor(() => expect(copy.getAttribute('aria-label')).toBe('Skopiowano'));
});

test('odpowiedź modelu ma przycisk „Kopiuj odpowiedź”, który kopiuje całą treść', async () => {
  const writeText = await renderAnswer();
  expect(screen.getAllByRole('button', { name: 'Kopiuj odpowiedź' })).toHaveLength(1);
  screen.getByRole('button', { name: 'Kopiuj odpowiedź' }).click();
  expect(writeText).toHaveBeenCalledWith(ANSWER);
  expect(await screen.findByRole('button', { name: 'Skopiowano' })).toBeTruthy();
});
