import { DeferBlockBehavior } from '@angular/core/testing';
import { Router } from '@angular/router';
import { signal } from '@angular/core';
import { afterEach, expect, test, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/angular';
import { TestBed } from '@angular/core/testing';
import { TauriService } from '../../core/tauri.service';
import { AppState, PANE_FOCUSED } from '../../core/app-state';
import {
  KitItem,
  KnowledgeBase,
  AgentToolPayload,
  AppSettings,
  Message,
  ProcessInfo,
  StreamDonePayload,
  ModelEfforts,
} from '../../core/types';
import { readDraft } from '../../core/drafts';
import { ChatComponent, isAtBottom } from './chat.component';
import { ConnectionModel } from '../../core/connection.model';
import { ContextMenuService } from '../../core/context-menu';
import { MarkdownService } from '../../core/markdown.service';

/** A line of a diff by its whole text (its sign and colored words are separate elements). */
const diffLine = (text: string) => (_: string, el: Element | null) =>
  el?.parentElement?.className === 'diff' && el.textContent === text;

function mockTauri() {
  const calls: { sessionId: string; message: string; model: string }[] = [];
  const handlers = {
    chunk: null as null | ((p: { sessionId: string; delta: string }) => void),
    done: null as null | ((p: StreamDonePayload) => void),
    reasoning: null as null | ((p: { sessionId: string; delta: string }) => void),
    tool: null as null | ((p: AgentToolPayload) => void),
    notice: null as null | ((p: { sessionId: string; message: string }) => void),
    err: null as null | ((p: { sessionId: string; message: string }) => void),
    steered: null as null | ((p: { sessionId: string; count: number }) => void),
    usage: null as
      | null
      | ((p: { sessionId: string; promptTokens: number; completionTokens: number | null }) => void),
  };
  const steers: [string, string][] = [];
  const cancels: string[] = [];
  const decisions: [string, string, string][] = [];
  const agentCalls: { sessionId: string; message: string; model: string }[] = [];
  const tauri = new TauriService();
  tauri.modelCapabilities = (_model: string, _session?: string, lists?: ModelEfforts[]) =>
    Promise.resolve({
      thinking: {
        control: 'levels' as const,
        levels: lists?.[0]?.levels ?? ['none', 'low', 'medium', 'high'],
        source: 'default' as const,
      },
      streamUsage: { supported: true, source: 'default' as const },
      tools: { supported: true, source: 'default' as const },
      vision: { supported: true, source: 'default' as const },
      confirmed: [],
    });
  tauri.getMessages = () => Promise.resolve([] as Message[]);
  tauri.replyRunning = () => Promise.resolve(false);
  tauri.sessionSummary = () => Promise.resolve(null);
  tauri.sessionProcesses = () => Promise.resolve([]);
  tauri.projectKit = () => Promise.resolve([]);
  tauri.knowledgeBases = () => Promise.resolve([]);
  tauri.projectCheck = () => Promise.resolve({ command: '', enabled: false, suggestions: [] });
  tauri.gitBranches = () => Promise.resolve(null);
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
  tauri.onChunk = (cb) => {
    handlers.chunk = cb;
    return Promise.resolve(() => {});
  };
  tauri.onDone = (cb) => {
    handlers.done = cb;
    return Promise.resolve(() => {});
  };
  tauri.onReasoning = (cb) => {
    handlers.reasoning = cb;
    return Promise.resolve(() => {});
  };
  tauri.onAgentTool = (cb) => {
    handlers.tool = cb;
    return Promise.resolve(() => {});
  };
  tauri.onAgentNotice = (cb) => {
    handlers.notice = cb;
    return Promise.resolve(() => {});
  };
  tauri.chatAgent = (req: { sessionId: string; message: string; model: string }) => {
    agentCalls.push(req);
    return Promise.resolve();
  };
  tauri.onError = (cb) => {
    handlers.err = cb;
    return Promise.resolve(() => {});
  };
  tauri.onUsage = (cb) => {
    handlers.usage = cb;
    return Promise.resolve(() => {});
  };
  tauri.onAgentSteered = (cb) => {
    handlers.steered = cb;
    return Promise.resolve(() => {});
  };
  tauri.steerChat = (sessionId: string, message: string) => {
    steers.push([sessionId, message]);
    return Promise.resolve(true);
  };
  return { tauri, calls, handlers, cancels, agentCalls, decisions, steers };
}

function makeState(init: { sessionId: string | null; model?: string; agent?: boolean }) {
  const st = new AppState();
  if (init.agent !== undefined) st.setSettings({ agentEnabled: init.agent } as AppSettings);
  if (init.sessionId) st.setSessionId(init.sessionId);
  if (init.model) st.setModel(init.model);
  return st;
}

function msg(id: number, role: string, content: string): Message {
  return {
    id,
    role,
    content,
    toolCalls: null,
    toolCallId: null,
    toolName: null,
    isError: 0,
    timestamp: id,
    cancelled: false,
    reasoning: null,
    reasoningMs: null,
    model: null,
    attachments: [],
    stats: null,
    checkpoint: null,
  };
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

  const userLabel = (await screen.findByText('Witaj, świecie'))
    .closest('.msg')
    ?.querySelector('.msg-role');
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

test('wynik wyszukiwania: rozmowa przewinięta do znalezionej wiadomości, wyróżnionej na chwilę', async () => {
  const { tauri } = mockTauri();
  const history = Array.from({ length: 30 }, (_, i) =>
    msg(i + 1, i % 2 ? 'assistant' : 'user', `Wiadomość ${i + 1}`),
  );
  tauri.getMessages = () => Promise.resolve(history);
  const state = makeState({ sessionId: null, model: 'm' });
  const scrolled: string[] = [];
  const original = Element.prototype.scrollIntoView;
  Element.prototype.scrollIntoView = function (this: Element) {
    scrolled.push(this.textContent ?? '');
  };
  try {
    await render(ChatComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: state },
      ],
    });
    state.focusMessage.set({ sessionId: 's1', messageId: 6 });
    state.setSessionId('s1');
    await screen.findByText('Wiadomość 30');
    await waitFor(() =>
      expect(document.querySelector('.msg.found')?.textContent).toContain('Wiadomość 6'),
    );
    expect(scrolled.some((t) => t.includes('Wiadomość 6'))).toBe(true);
    expect(state.focusMessage(), 'used once').toBeNull();
  } finally {
    Element.prototype.scrollIntoView = original;
  }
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

  handlers.done?.({
    sessionId: 's1',
    fullText: 'Pierwszy fragment. Pełna odpowiedź.',
    cancelled: false,
    reasoning: null,
    reasoningMs: null,
    stats: null,
  });
  expect(await screen.findByText(/pełna odpowiedź/i)).toBeTruthy();
  expect(document.querySelector('.msg-assistant.live')).toBeNull();
});

test('uwaga o kontekście zostaje pod odpowiedzią do następnego pytania', async () => {
  const { tauri, handlers } = mockTauri();
  const fixture = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen' }) },
    ],
  });
  await typeAndSend(fixture, 'Bardzo długie pytanie');
  handlers.notice?.({ sessionId: 's1', message: 'Pytanie nie mieści się w kontekście modelu' });
  handlers.done?.({
    sessionId: 's1',
    fullText: 'Odpowiedź mimo to.',
    cancelled: false,
    reasoning: null,
    reasoningMs: null,
    stats: null,
  });
  expect(await screen.findByText(/odpowiedź mimo to/i)).toBeTruthy();
  // The reply is over, the warning stays where it can be read.
  expect(screen.getByText(/nie mieści się w kontekście/)).toBeTruthy();
  await typeAndSend(fixture, 'Krótsze pytanie');
  await waitFor(() => expect(screen.queryByText(/nie mieści się w kontekście/)).toBeNull());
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

  handlers.done?.({
    sessionId: 's1',
    fullText: 'Częś',
    cancelled: true,
    reasoning: null,
    reasoningMs: null,
    stats: null,
  });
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

test('odpowiedź w toku w jednej rozmowie nie blokuje innej: tam można pisać i wysyłać, Esc i Stop dotyczą tylko jej', async () => {
  const { tauri, cancels, calls, handlers } = mockTauri();
  tauri.getMessages = (sid: string) =>
    Promise.resolve(sid === 's2' ? [msg(1, 'user', 'Stara rozmowa')] : []);
  const state = makeState({ sessionId: 's1', model: 'qwen' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await typeAndSend(document as unknown, 'Pytanie');
  await screen.findByRole('button', { name: /zatrzymaj/i });
  expect(document.querySelector('.typing-bubble')).toBeTruthy();

  state.setSessionId('s2');
  await screen.findByText('Stara rozmowa');
  await waitFor(() => expect(document.querySelector('.typing-bubble')).toBeNull());
  expect(screen.queryByRole('button', { name: /zatrzymaj/i })).toBeNull();
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
  expect(cancels, 'Esc does not stop the reply in the other conversation').toEqual([]);
  // s1's stream goes on in the background: nothing of it shows up here.
  handlers.chunk?.({ sessionId: 's1', delta: 'Odpowiedź dla s1' });
  await typeAndSend(document as unknown, 'Pytanie w drugiej');
  await waitFor(() => expect(calls.map((c) => c.sessionId)).toEqual(['s1', 's2']));
  await screen.findByRole('button', { name: /zatrzymaj/i });
  expect(screen.queryByText(/Odpowiedź dla s1/)).toBeNull();

  // s1 ends while s2 is on screen: s2 keeps working.
  handlers.done?.(done('s1', 'Odpowiedź dla s1 — koniec'));
  await new Promise((r) => setTimeout(r, 30));
  expect(screen.getByRole('button', { name: /zatrzymaj/i })).toBeTruthy();
  (screen.getByRole('button', { name: /zatrzymaj/i }) as HTMLButtonElement).click();
  await waitFor(() => expect(cancels).toEqual(['s2']));
});

test('powrót do rozmowy, której odpowiedź wciąż płynie: widać tekst napisany w międzyczasie', async () => {
  const { tauri, handlers } = mockTauri();
  tauri.getMessages = (sid: string) =>
    Promise.resolve(sid === 's1' ? [msg(1, 'user', 'Pytanie')] : []);
  const state = makeState({ sessionId: 's1', model: 'qwen' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await typeAndSend(document as unknown, 'Pytanie');
  handlers.chunk?.({ sessionId: 's1', delta: 'Początek ' });
  await screen.findByText(/Początek/);
  state.setSessionId('s2');
  await waitFor(() => expect(screen.queryByText(/Początek/)).toBeNull());
  handlers.chunk?.({ sessionId: 's1', delta: 'i środek' });
  state.setSessionId('s1');
  await screen.findByText(/Początek i środek/);
  handlers.chunk?.({ sessionId: 's1', delta: ' oraz koniec' });
  await screen.findByText(/Początek i środek oraz koniec/);
});

test('kolejka należy do rozmowy: wiadomość z kolejki idzie do swojej rozmowy, nawet gdy na ekranie jest inna', async () => {
  const { tauri, calls, handlers } = mockTauri();
  const state = makeState({ sessionId: 's1', model: 'qwen' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await typeAndSend(document as unknown, 'Pytanie');
  await waitFor(() => expect(calls.length).toBe(1));
  await typeKey('dopisek do s1');
  expect(await screen.findByText(/w kolejce/i)).toBeTruthy();

  state.setSessionId('s2');
  await waitFor(() => expect(screen.queryByText(/w kolejce/i)).toBeNull());
  handlers.done?.(done('s1', 'Odp'));
  await waitFor(() => expect(calls.length).toBe(2));
  expect(calls[1]).toMatchObject({ sessionId: 's1', message: 'dopisek do s1' });
  expect(screen.queryByText('dopisek do s1'), 'no echo in the other conversation').toBeNull();
});

test('czat w tle (inna zakładka otwarta): Esc nie przerywa odpowiedzi', async () => {
  const { tauri, cancels } = mockTauri();
  const { fixture } = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen' }) },
    ],
  });
  await typeAndSend(document as unknown, 'Pytanie');
  await screen.findByRole('button', { name: /zatrzymaj/i });
  // the router keeps the chat alive but takes it out of the page while e.g. Ustawienia is open
  const host = fixture.nativeElement as HTMLElement;
  const parent = host.parentElement!;
  host.remove();
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
  expect(cancels).toEqual([]);
  parent.appendChild(host);
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
  expect(cancels).toEqual(['s1']);
});

test('panel obok, który nie jest aktywny: Esc nie przerywa jego odpowiedzi, Ctrl+F go nie dotyczy', async () => {
  const { tauri, cancels } = mockTauri();
  const focused = signal(false);
  const state = makeState({ sessionId: 's1', model: 'qwen' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
      { provide: PANE_FOCUSED, useValue: focused },
    ],
  });
  await typeAndSend(document as unknown, 'Pytanie');
  await screen.findByRole('button', { name: /zatrzymaj/i });
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
  state.requestFind();
  await new Promise((r) => setTimeout(r, 20));
  expect(cancels).toEqual([]);
  expect(screen.queryByRole('search')).toBeNull();
  focused.set(true);
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
  expect(cancels).toEqual(['s1']);
});

test('przerwana wiadomość z historii ma etykietę „przerwano”', async () => {
  const { tauri } = mockTauri();
  tauri.getMessages = () =>
    Promise.resolve([
      msg(1, 'user', 'Pytanie'),
      { ...msg(2, 'assistant', 'Urwana'), cancelled: true },
    ]);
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
  handlers.done?.({
    sessionId: 's2',
    fullText: 'obca treść',
    cancelled: false,
    reasoning: null,
    reasoningMs: null,
    stats: null,
  });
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
  handlers.done?.({
    sessionId: 's1',
    fullText: 'Odpowiedź',
    cancelled: false,
    reasoning: 'Sprawdzam plan.',
    reasoningMs: 6200,
    stats: null,
  });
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
  expect(agentCalls.map((c) => c.message)).toEqual(['Sprawdź plik']);
  expect(calls).toEqual([]);
});

test('agent na żywo: karty narzędzi i krok, po zakończeniu historia z kartami', async () => {
  const { tauri, handlers } = mockTauri();
  let loads = 0;
  const assistantCall = {
    ...msg(2, 'assistant', ''),
    toolCalls: JSON.stringify([
      {
        id: 'c1',
        type: 'function',
        function: { name: 'read_file', arguments: '{"path":"a.sql"}' },
      },
    ]),
  };
  const toolResult = { ...msg(3, 'tool', 'SELECT 1;'), toolCallId: 'c1', toolName: 'read_file' };
  tauri.getMessages = () => {
    loads++;
    return Promise.resolve(
      loads === 1
        ? []
        : [
            msg(1, 'user', 'Sprawdź plik'),
            assistantCall,
            toolResult,
            msg(4, 'assistant', 'Plik ma jedno zapytanie.'),
          ],
    );
  };
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen', agent: true }) },
    ],
  });
  await typeAndSend(document as unknown, 'Sprawdź plik');
  const base = {
    sessionId: 's1',
    callId: 'c1',
    name: 'read_file',
    arguments: '{"path":"a.sql"}',
    reason: null,
    step: 1,
    maxSteps: 8,
    preview: null,
  };
  handlers.tool?.({ ...base, status: 'running', output: null, durationMs: null });
  expect(await screen.findByText(/w toku/i)).toBeTruthy();
  expect(screen.getByText(/krok 1\/8/i)).toBeTruthy();
  handlers.tool?.({
    ...base,
    callId: 'c0',
    step: 2,
    maxSteps: 0,
    status: 'running',
    output: null,
    durationMs: null,
  });
  expect(await screen.findByText(/krok 2$/i)).toBeTruthy(); // no limit: no "/max"
  handlers.tool?.({
    ...base,
    callId: 'c0',
    step: 2,
    maxSteps: 0,
    status: 'done',
    output: 'ok',
    durationMs: 1,
  });
  handlers.tool?.({ ...base, status: 'done', output: 'SELECT 1;', durationMs: 4 });
  expect(await screen.findByText(/wykonano · 4 ms/i)).toBeTruthy();

  handlers.done?.({
    sessionId: 's1',
    fullText: 'Plik ma jedno zapytanie.',
    cancelled: false,
    reasoning: null,
    reasoningMs: null,
    stats: null,
  });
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
    sessionId: 's1',
    callId: 'c7',
    name: 'read_file',
    arguments: '{"path":"C:\\\\Windows\\\\win.ini"}',
    status: 'pending',
    reason: 'Ścieżka spoza dozwolonych katalogów',
    output: null,
    durationMs: null,
    step: 1,
    maxSteps: 8,
    preview: null,
  });
  (await screen.findByRole('button', { name: /^zezwól$/i })).click();
  expect(decisions).toEqual([['s1', 'c7', 'allow']]);
});

test('powrót do rozmowy z odpowiedzią agenta w toku pokazuje jej karty — także zgodę, na którą czeka', async () => {
  const { tauri, handlers, decisions } = mockTauri();
  const state = makeState({ sessionId: 'a', model: 'qwen', agent: true });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await typeAndSend(document as unknown, 'Zrób apkę todo');
  const card = (callId: string, name: string, status: string, args: string) => ({
    sessionId: 'a',
    callId,
    name,
    arguments: args,
    status,
    reason: status === 'pending' ? 'Zapis pliku' : null,
    output: null,
    durationMs: null,
    step: 1,
    maxSteps: 0,
    preview: null,
  });
  // The user looks at another session (e.g. the subtask) while A works…
  state.setSessionId('b');
  handlers.tool?.(card('c1', 'delegate_task', 'done', '{"task":"Zaprojektuj","title":"Projekt"}'));
  handlers.tool?.(card('c2', 'write_file', 'pending', '{"path":"todo.html","content":"x"}'));
  // …and comes back: what the run did so far is there again.
  tauri.liveToolCalls = vi.fn(() =>
    Promise.resolve([
      card('c1', 'delegate_task', 'done', '{"task":"Zaprojektuj","title":"Projekt"}'),
      card('c2', 'write_file', 'pending', '{"path":"todo.html","content":"x"}'),
    ]),
  );
  state.setSessionId('a');
  expect(await screen.findByRole('group', { name: 'Podzadanie: Projekt' })).toBeTruthy();
  (await screen.findByRole('button', { name: /^zezwól$/i })).click();
  expect(decisions).toEqual([['a', 'c2', 'allow']]);
  expect(tauri.liveToolCalls).toHaveBeenCalledWith('a');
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
    return Promise.resolve({ id: 'nowa', title, createdAt: 5, updatedAt: 5, projectDir: null });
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
  Object.defineProperty(feed, 'scrollTop', {
    configurable: true,
    value: scrollTop,
    writable: true,
  });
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

test('mały przyrost (przyciski pod gotową odpowiedzią) też przewija do samego końca', async () => {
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
  handlers.chunk?.({ sessionId: 's1', delta: 'Raz' });
  await screen.findByText('Raz');
  const scrollTo = vi.fn();
  feed.scrollTo = scrollTo;
  // grows by less than the slack of `isAtBottom`
  Object.defineProperty(feed, 'scrollHeight', { configurable: true, value: 2030 });
  handlers.chunk?.({ sessionId: 's1', delta: ' dwa' });
  await screen.findByText('Raz dwa');
  await waitFor(() => expect(scrollTo).toHaveBeenCalledWith({ top: 2030 }));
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
  await new Promise((r) => setTimeout(r, 50));
  expect(scrollTo).not.toHaveBeenCalled();

  handlers.done?.({
    sessionId: 's1',
    fullText: 'Czytam starsze',
    cancelled: false,
    reasoning: null,
    reasoningMs: null,
    stats: null,
  });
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
  // icons only (mockup v8): the name is for screen readers, the tooltip for the eye
  const actions = document.querySelector('.msg-assistant .msg-actions')!;
  for (const b of Array.from(actions.querySelectorAll('button.msg-icon'))) {
    expect(b.textContent?.trim()).toBe('');
    expect(b.getAttribute('data-tip')).toBeTruthy();
  }
  screen.getByRole('button', { name: 'Kopiuj odpowiedź' }).click();
  expect(writeText).toHaveBeenCalledWith(ANSWER);
  expect(await screen.findByRole('button', { name: 'Skopiowano' })).toBeTruthy();
});

const HTML_ANSWER = 'Strona:\n\n```html\n<button>Kliknij</button>\n```\n\nGotowe.';

async function renderArtifactAnswer(answer = HTML_ANSWER) {
  const { tauri } = mockTauri();
  const pages: string[] = [];
  const saved: [string, string][] = [];
  tauri.getMessages = () =>
    Promise.resolve([msg(1, 'user', 'Zrób przycisk'), msg(2, 'assistant', answer)]);
  tauri.putArtifact = (html: string) => {
    pages.push(html);
    return Promise.resolve('http://artifact.localhost/a' + pages.length);
  };
  tauri.saveArtifact = (kind: string, code: string) => {
    saved.push([kind, code]);
    return Promise.resolve('C:/Users/x/Downloads/artefakt.html');
  };
  const state = makeState({ sessionId: 's1', model: 'qwen' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await screen.findByText('Gotowe.');
  return { pages, saved, state };
}

test('„Podgląd” pod blokiem html otwiera panel z izolowaną ramką; Esc zamyka i oddaje fokus', async () => {
  const { pages, saved } = await renderArtifactAnswer();
  const open = await screen.findByRole('button', { name: 'Podgląd' });
  open.click();
  const panel = await screen.findByRole('region', { name: 'Podgląd artefaktu' });
  await waitFor(() =>
    expect(panel.querySelector('iframe')?.getAttribute('src')).toBe('http://artifact.localhost/a1'),
  );
  expect(pages[0]).toContain('<body><button>Kliknij</button></body>');

  screen.getByRole('button', { name: 'Odśwież' }).click();
  await waitFor(() =>
    expect(panel.querySelector('iframe')?.getAttribute('src')).toBe('http://artifact.localhost/a2'),
  );

  screen.getByRole('button', { name: 'Zapisz plik' }).click();
  await waitFor(() => expect(saved).toEqual([['html', '<button>Kliknij</button>']]));

  panel.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  await waitFor(() =>
    expect(screen.queryByRole('region', { name: 'Podgląd artefaktu' })).toBeNull(),
  );
  expect(document.activeElement).toBe(open);
});

test('błąd składni Mermaid jest pokazany w panelu zamiast podglądu', async () => {
  const { pages } = await renderArtifactAnswer(
    'Diagram:\n\n```mermaid\ngraph TD\n  A -->\n```\n\nGotowe.',
  );
  (await screen.findByRole('button', { name: 'Podgląd' })).click();
  const alert = await screen.findByRole('alert', {}, { timeout: 5000 });
  expect(alert.textContent).toContain('Nie udało się narysować diagramu');
  expect(pages).toEqual([]);
});

test('zmiana sesji zamyka podgląd', async () => {
  const { state } = await renderArtifactAnswer();
  (await screen.findByRole('button', { name: 'Podgląd' })).click();
  await screen.findByRole('region', { name: 'Podgląd artefaktu' });
  state.setSessionId('s2');
  await waitFor(() =>
    expect(screen.queryByRole('region', { name: 'Podgląd artefaktu' })).toBeNull(),
  );
});

function filesOf(...files: File[]): FileList {
  const dt = new DataTransfer();
  for (const f of files) dt.items.add(f);
  return dt.files;
}

function attachTauri() {
  const m = mockTauri();
  m.tauri.inspectAttachment = (input) =>
    input.name.endsWith('.doc')
      ? Promise.reject('stary.doc: nieobsługiwany format (.doc)')
      : Promise.resolve({
          kind: input.name.endsWith('.png') ? 'image' : 'text',
          chars: 4,
          truncated: false,
        });
  m.tauri.chatStream = (req) => {
    (m.calls as unknown[]).push(req);
    return Promise.resolve();
  };
  return m;
}

test('PDF w trakcie odczytu: chip mówi, że skan może potrwać (OCR)', async () => {
  const { tauri } = attachTauri();
  tauri.inspectAttachment = () => new Promise(() => {});
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  const picker = (await waitFor(() =>
    document.querySelector('input[type=file]'),
  )) as HTMLInputElement;
  picker.files = filesOf(new File(['%PDF'], 'umowa.pdf'), new File(['x'], 'plan.md'));
  picker.dispatchEvent(new Event('change'));
  expect(await screen.findByText('odczytywanie… (skan może potrwać)')).toBeTruthy();
  expect(screen.getByText('sprawdzanie…'), 'other files as before').toBeTruthy();
});

test('spinacz dołącza pliki: chipy w kompozytorze, wysyłka z załącznikami, echo z chipem', async () => {
  const { tauri, calls } = attachTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  expect(await screen.findByRole('button', { name: /dołącz pliki/i })).toBeTruthy();
  const picker = document.querySelector('input[type=file]') as HTMLInputElement;
  picker.files = filesOf(new File(['abcd'], 'plan.md', { type: 'text/markdown' }));
  picker.dispatchEvent(new Event('change'));
  expect(await screen.findByText('plan.md')).toBeTruthy();
  await waitFor(() => expect(screen.getByText(/4 znaki/)).toBeTruthy());

  // tylko załącznik, bez tekstu — można wysłać
  const send = screen.getByRole('button', { name: /wyślij/i }) as HTMLButtonElement;
  await waitFor(() => expect(send.disabled).toBe(false));
  send.click();
  await waitFor(() => expect(calls.length).toBe(1));
  const req = calls[0] as { message: string; attachments?: { name: string; dataBase64: string }[] };
  expect(req.message).toBe('');
  expect(req.attachments?.[0]).toMatchObject({ name: 'plan.md', dataBase64: btoa('abcd') });
  // kompozytor wyczyszczony, a echo w historii pokazuje plik
  await waitFor(() =>
    expect(document.querySelector('.chat-composer app-attachment-chip')).toBeNull(),
  );
  expect(document.querySelector('.msg-user app-attachment-chip')?.textContent).toContain('plan.md');
});

test('upuszczony plik w złym formacie pokazuje błąd i blokuje wysyłkę do usunięcia', async () => {
  const { tauri } = attachTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1' }) },
    ],
  });
  const composer = (await screen.findByRole('button', { name: /dołącz pliki/i })).closest('form')!;
  const dt = new DataTransfer();
  dt.items.add(new File(['x'], 'stary.doc'));
  composer.dispatchEvent(
    new DragEvent('drop', { dataTransfer: dt, bubbles: true, cancelable: true }),
  );
  expect((await screen.findByRole('alert')).textContent).toContain('nieobsługiwany format');

  const input = (await screen.findByPlaceholderText(/napi/i)) as HTMLTextAreaElement;
  input.value = 'hej';
  input.dispatchEvent(new Event('input'));
  const send = screen.getByRole('button', { name: /wyślij/i }) as HTMLButtonElement;
  expect(send.disabled).toBe(true);
  screen.getByRole('button', { name: 'Usuń załącznik stary.doc' }).click();
  await waitFor(() => expect(send.disabled).toBe(false));
});

test('obraz wklejony ze schowka trafia do załączników', async () => {
  const { tauri } = attachTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1' }) },
    ],
  });
  const input = (await screen.findByPlaceholderText(/napi/i)) as HTMLTextAreaElement;
  const dt = new DataTransfer();
  dt.items.add(new File([new Uint8Array([0x89, 0x50])], 'image.png', { type: 'image/png' }));
  input.dispatchEvent(
    new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true }),
  );
  expect(await screen.findByText('image.png')).toBeTruthy();
});

test('obraz z historii pokazuje miniaturę pobraną z backendu', async () => {
  const { tauri } = attachTauri();
  tauri.getMessages = () =>
    Promise.resolve([
      {
        ...msg(1, 'user', 'co to?'),
        attachments: [
          {
            id: 42,
            name: 'kot.jpg',
            mime: 'image/jpeg',
            kind: 'image',
            size: 2048,
            chars: 0,
            truncated: false,
          },
        ],
      },
    ]);
  const asked: number[] = [];
  tauri.attachmentImage = (id) => {
    asked.push(id);
    return Promise.resolve('data:image/jpeg;base64,AAAA');
  };
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1' }) },
    ],
  });
  expect(await screen.findByText('kot.jpg')).toBeTruthy();
  await waitFor(() =>
    expect((screen.getByRole('img') as HTMLImageElement).src).toContain('data:image/jpeg'),
  );
  expect(asked).toEqual([42]);
});

test('kliknięcie miniatury obrazu w wiadomości otwiera powiększenie, Esc je zamyka', async () => {
  const { tauri } = attachTauri();
  tauri.getMessages = () =>
    Promise.resolve([
      {
        ...msg(1, 'user', 'co to?'),
        attachments: [
          {
            id: 42,
            name: 'kot.jpg',
            mime: 'image/jpeg',
            kind: 'image',
            size: 2048,
            chars: 0,
            truncated: false,
          },
        ],
      },
    ]);
  tauri.attachmentImage = () => Promise.resolve('data:image/jpeg;base64,AAAA');
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1' }) },
    ],
  });
  const zoom = await screen.findByRole('button', { name: 'Powiększ obraz kot.jpg' });
  zoom.click();
  const dialog = await screen.findByRole('dialog', { name: 'kot.jpg' });
  expect((dialog.querySelector('img') as HTMLImageElement).src).toContain('data:image/jpeg');
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'kot.jpg' })).toBeNull());
});

test('odpowiedź pokazuje szybkość, a kompozytor zajęty kontekst modelu', async () => {
  const { tauri } = mockTauri();
  tauri.modelContext = () => Promise.resolve(32768);
  tauri.getMessages = () =>
    Promise.resolve([
      msg(1, 'user', 'hej'),
      {
        ...msg(2, 'assistant', 'cześć'),
        stats: {
          promptTokens: 1200,
          completionTokens: 40,
          firstTokenMs: 500,
          genMs: 1000,
          hitLimit: false,
        },
      },
    ]);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen' }) },
    ],
  });
  expect(await screen.findByText('40 tokenów · 40,0 tok/s · 1. token po 0,5 s')).toBeTruthy();
  // a small ring fills with the used share; the numbers are in its name, tooltip and panel
  const ring = await screen.findByRole('button', { name: /1240 z 32\s768 tokenów \(4%\)/ });
  expect(ring.querySelector('.ctx-ring-fill')?.getAttribute('stroke-dasharray')).toBe('4 100');
});

test('statystyki z chat/done trafiają do zakończonej odpowiedzi', async () => {
  const { tauri, handlers } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1' }) },
    ],
  });
  await typeAndSend(null, 'hej');
  handlers.chunk?.({ sessionId: 's1', delta: 'ok' });
  handlers.done?.({
    sessionId: 's1',
    fullText: 'ok',
    cancelled: false,
    reasoning: null,
    reasoningMs: null,
    stats: {
      promptTokens: 10,
      completionTokens: 2,
      firstTokenMs: 100,
      genMs: 1000,
      hitLimit: false,
    },
  });
  expect(await screen.findByText('2 tokeny · 2,0 tok/s · 1. token po 0,1 s')).toBeTruthy();
});

function rewindTauri(stored: Message[]) {
  const m = mockTauri();
  const rewinds: [string, number, string | null][] = [];
  m.tauri.getMessages = () => Promise.resolve(stored);
  m.tauri.rewindSession = (sid, id, content) => {
    rewinds.push([sid, id, content ?? null]);
    return Promise.resolve();
  };
  return { ...m, rewinds };
}

test('„Ponów” odpowiada jeszcze raz na ostatnią wiadomość (bez zapisywania jej drugi raz)', async () => {
  const { tauri, calls, rewinds } = rewindTauri([
    msg(10, 'user', 'pierwsze'),
    msg(11, 'assistant', 'a1'),
    msg(12, 'user', 'drugie'),
    msg(13, 'assistant', 'słaba odpowiedź'),
  ]);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  const retry = await screen.findAllByRole('button', { name: 'Ponów odpowiedź' });
  expect(retry.length).toBe(1); // tylko pod ostatnią odpowiedzią
  retry[0].click();
  await waitFor(() => expect(calls.length).toBe(1));
  expect(rewinds).toEqual([['s1', 12, null]]);
  expect(calls[0]).toMatchObject({ sessionId: 's1', message: 'drugie', regenerate: true });
  expect(screen.queryByText('słaba odpowiedź')).toBeNull();
});

test('edycja wiadomości: nowa treść, późniejsze wiadomości znikają, odpowiedź od nowa', async () => {
  const { tauri, calls, rewinds } = rewindTauri([
    msg(10, 'user', 'pierwsze'),
    msg(11, 'assistant', 'a1'),
    msg(12, 'user', 'drugie'),
    msg(13, 'assistant', 'a2'),
  ]);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  const edits = await screen.findAllByRole('button', { name: 'Edytuj wiadomość' });
  edits[0].click();
  const box = (await screen.findByRole('textbox', {
    name: 'Treść wiadomości',
  })) as HTMLTextAreaElement;
  expect(box.value).toBe('pierwsze');
  box.value = 'poprawione';
  box.dispatchEvent(new Event('input'));
  screen.getByRole('button', { name: 'Wyślij ponownie' }).click();
  await waitFor(() => expect(calls.length).toBe(1));
  expect(rewinds).toEqual([['s1', 10, 'poprawione']]);
  expect(calls[0]).toMatchObject({ message: 'poprawione', regenerate: true });
  expect(await screen.findByText('poprawione')).toBeTruthy();
  expect(screen.queryByText('a1')).toBeNull();
  expect(screen.queryByText('drugie')).toBeNull();
});

test('edytor wiadomości: pełna szerokość karty, wysokość według treści, fokus na końcu tekstu', async () => {
  const long = Array.from({ length: 8 }, (_, i) => 'wiersz ' + i).join('\n');
  const { tauri } = rewindTauri([msg(10, 'user', long), msg(11, 'assistant', 'a1')]);
  const { container } = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1' }) },
    ],
  });
  (await screen.findByRole('button', { name: 'Edytuj wiadomość' })).click();
  const box = (await screen.findByRole('textbox', {
    name: 'Treść wiadomości',
  })) as HTMLTextAreaElement;
  await waitFor(() => expect(document.activeElement).toBe(box));
  expect(box.selectionStart).toBe(long.length);
  expect(box.scrollHeight).toBeLessThanOrEqual(box.clientHeight + 1);
  const feed = container.querySelector('.msg-user')!.parentElement!.clientWidth;
  const card = container.querySelector<HTMLElement>('.msg-user')!.offsetWidth;
  expect(card).toBeGreaterThanOrEqual(Math.min(720, feed * 0.8) - 1);
});

test('anulowanie edycji zostawia wiadomość bez zmian', async () => {
  const { tauri, rewinds } = rewindTauri([msg(10, 'user', 'pierwsze'), msg(11, 'assistant', 'a1')]);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1' }) },
    ],
  });
  (await screen.findByRole('button', { name: 'Edytuj wiadomość' })).click();
  (await screen.findByRole('button', { name: 'Anuluj edycję' })).click();
  await waitFor(() =>
    expect(screen.queryByRole('textbox', { name: 'Treść wiadomości' })).toBeNull(),
  );
  expect(screen.getByText('pierwsze')).toBeTruthy();
  expect(rewinds).toEqual([]);
});

test('bardzo długi ciąg bez spacji (rozumowanie i odpowiedź) nie rozpycha czatu w poziomie', async () => {
  const { tauri, handlers } = mockTauri();
  const long = Array.from({ length: 400 }, (_, i) => i).join(',');
  tauri.getMessages = () => Promise.resolve([{ ...msg(1, 'assistant', 'Tablica: ' + long) }]);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1' }) },
    ],
  });
  await screen.findByText(/Tablica:/);
  await typeAndSend(null, 'hej');
  handlers.reasoning?.({ sessionId: 's1', delta: 'const perm = [' + long + '];' });
  await screen.findByText(/const perm/);
  const feed = document.querySelector('.chat-feed') as HTMLElement;
  for (const el of [feed, ...Array.from(document.querySelectorAll<HTMLElement>('.msg'))]) {
    expect(el.scrollWidth, el.className).toBeLessThanOrEqual(el.clientWidth + 1);
  }
});

test('odpowiedź ucięta przez max_tokens: ostrzeżenie, a przy samym rozumowaniu — „Ponów” i link do ustawień', async () => {
  const { tauri } = mockTauri();
  const hit = {
    promptTokens: 900,
    completionTokens: 4096,
    firstTokenMs: 200,
    genMs: 40000,
    hitLimit: true,
  };
  tauri.getMessages = () =>
    Promise.resolve([
      msg(1, 'user', 'pierwsze'),
      { ...msg(2, 'assistant', 'Połowa odpowie'), stats: hit },
      msg(3, 'user', 'drugie'),
      { ...msg(4, 'assistant', ''), reasoning: 'myślę długo…', stats: hit },
    ]);
  const state = makeState({ sessionId: 's1' });
  state.setSettings({ maxTokens: 4096 } as AppSettings);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  const notes = await screen.findAllByRole('note');
  expect(notes[0].textContent).toContain('ucięta');
  expect(notes[0].textContent, 'named like the setting').toContain('limit długości odpowiedzi');
  expect(notes[1].textContent).toContain('limit długości odpowiedzi');
  expect(notes[1].textContent).toContain('nie zdążył odpowiedzieć');
  expect(notes[1].textContent).toContain('4096');
  expect(screen.getAllByRole('button', { name: /zmień limit/i }).length).toBe(2);
  expect(screen.getByRole('button', { name: 'Ponów odpowiedź' })).toBeTruthy();
});

test('„Kontynuuj” dopisuje ciąg dalszy uciętej odpowiedzi i przeładowuje historię', async () => {
  const { tauri, handlers } = mockTauri();
  const hit = {
    promptTokens: 900,
    completionTokens: 4096,
    firstTokenMs: 200,
    genMs: 40000,
    hitLimit: true,
  };
  let stored: Message[] = [
    msg(1, 'user', 'opisz'),
    { ...msg(2, 'assistant', 'Połowa odpowie'), stats: hit },
  ];
  tauri.getMessages = () => Promise.resolve(stored);
  const calls: [string, number, string][] = [];
  tauri.continueReply = (sid, id, model) => {
    calls.push([sid, id, model]);
    return Promise.resolve();
  };
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen' }) },
    ],
  });
  (await screen.findByRole('button', { name: 'Kontynuuj' })).click();
  await waitFor(() => expect(calls).toEqual([['s1', 2, 'qwen']]));
  handlers.chunk?.({ sessionId: 's1', delta: 'dzi ciąg dalszy.' });
  stored = [msg(1, 'user', 'opisz'), msg(2, 'assistant', 'Połowa odpowiedzi ciąg dalszy.')];
  handlers.done?.({
    sessionId: 's1',
    fullText: 'dzi ciąg dalszy.',
    cancelled: false,
    reasoning: null,
    reasoningMs: null,
    stats: null,
  });
  expect(await screen.findByText('Połowa odpowiedzi ciąg dalszy.')).toBeTruthy();
  expect(screen.queryByRole('button', { name: 'Kontynuuj' })).toBeNull();
});

/** Opens the mode menu under the composer. */
async function openModes(): Promise<HTMLElement> {
  const chip = await screen.findByRole('button', { name: /^tryb rozmowy/i });
  chip.click();
  await screen.findByRole('dialog', { name: 'Tryb rozmowy' });
  return chip;
}
const choice = (name: RegExp | string) => screen.getByRole('radio', { name });
const isChosen = (name: RegExp | string) => choice(name).getAttribute('aria-checked') === 'true';

test('menu folderów: „Dodaj folder…” dokłada kolejne foldery, każdy da się usunąć i otworzyć', async () => {
  const { tauri } = mockTauri();
  const saved: [string, string[]][] = [];
  const picks = ['D:/Projekty/Repo', 'D:/Projekty/Api', 'D:/Projekty/Api'];
  tauri.pickFolder = vi.fn(() => Promise.resolve(picks.shift() ?? null));
  tauri.setSessionFolders = (sid, dirs) => {
    saved.push([sid, dirs]);
    return Promise.resolve();
  };
  tauri.openFolder = vi.fn(() => Promise.resolve());
  tauri.openTerminal = vi.fn(() => Promise.resolve());
  const state = makeState({ sessionId: 's1' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  (await screen.findByRole('button', { name: 'Foldery projektu' })).click();
  const add = await screen.findByRole('button', { name: 'Dodaj folder…' });
  expect(tauri.pickFolder, 'the menu comes first').not.toHaveBeenCalled();
  add.click();
  await waitFor(() => expect(state.folders()).toEqual(['D:/Projekty/Repo']));
  add.click();
  await waitFor(() => expect(saved.length).toBe(2));
  add.click();
  await waitFor(() => expect(tauri.pickFolder).toHaveBeenCalledTimes(3));
  expect(saved.at(-1), 'the same folder is not added twice').toEqual([
    's1',
    ['D:/Projekty/Repo', 'D:/Projekty/Api'],
  ]);
  expect(state.sessionPatch()?.patch).toEqual({
    projectDir: 'D:/Projekty/Repo',
    extraDirs: ['D:/Projekty/Api'],
  });
  (await screen.findByRole('button', { name: /terminal.*Api/ })).click();
  expect(tauri.openTerminal).toHaveBeenCalledWith('D:/Projekty/Api');
  screen.getByRole('button', { name: /eksploratorze.*Repo/i }).click();
  expect(tauri.openFolder).toHaveBeenCalledWith('D:/Projekty/Repo');
  screen.getByRole('button', { name: /usuń.*Repo/i }).click();
  await waitFor(() => expect(saved.at(-1)).toEqual(['s1', ['D:/Projekty/Api']]));
  expect(state.project(), 'the next folder becomes the main one').toBe('D:/Projekty/Api');
});

test('chip gałęzi: przełączenie woła gita, odmowa zostaje w menu, a w trakcie odpowiedzi jest blokada', async () => {
  const { tauri, handlers } = mockTauri();
  const on = (current: string) => ({
    current,
    detached: false,
    local: ['main', 'koszyk'],
    remote: [],
    copyOf: null,
  });
  let refuse = true;
  let now = 'main';
  tauri.gitBranches = () => Promise.resolve(on(now));
  tauri.switchGitBranch = vi.fn((_dir: string, branch: string) => {
    if (refuse) return Promise.reject('Git: a.txt');
    now = branch;
    return Promise.resolve(on(now));
  });
  const state = makeState({ sessionId: 's1', model: 'm' });
  state.project.set('D:/repo');
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  (await screen.findByRole('button', { name: 'Gałąź git: main' })).click();
  const other = await screen.findByRole('button', { name: 'koszyk' });
  other.click();
  expect((await screen.findByRole('alert')).textContent).toContain('a.txt');
  refuse = false;
  other.click();
  expect(await screen.findByRole('button', { name: 'Gałąź git: koszyk' })).toBeTruthy();
  expect(tauri.switchGitBranch).toHaveBeenLastCalledWith('D:/repo', 'koszyk');

  await typeAndSend(null, 'hej');
  (await screen.findByRole('button', { name: /gałąź git/i })).click();
  const main = await screen.findByRole('button', { name: 'main' });
  await waitFor(() => expect(main.getAttribute('aria-disabled')).toBe('true'));
  now = 'nowa-od-agenta';
  handlers.done?.({
    sessionId: 's1',
    fullText: 'ok',
    cancelled: false,
    reasoning: null,
    reasoningMs: null,
    stats: null,
  });
  expect(
    await screen.findByRole('button', { name: 'Gałąź git: nowa-od-agenta' }),
    'the agent switched it during the reply',
  ).toBeTruthy();
  expect(main.getAttribute('aria-disabled')).toBeNull();
});

test('nowa rozmowa dziedziczy wybrany projekt', async () => {
  const { tauri, calls } = mockTauri();
  tauri.createSession = () =>
    Promise.resolve({ id: 'n1', title: 'x', createdAt: 1, updatedAt: 1, projectDir: null });
  const pinned: [string, string[]][] = [];
  tauri.setSessionFolders = (sid, dirs) => {
    pinned.push([sid, dirs]);
    return Promise.resolve();
  };
  const state = makeState({ sessionId: null });
  state.setFolders(['D:/Repo', 'D:/Api']);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await typeAndSend(null, 'hej');
  await waitFor(() => expect(calls.length).toBe(1));
  expect(pinned).toEqual([['n1', ['D:/Repo', 'D:/Api']]]);
  expect(state.newSession()).toMatchObject({ projectDir: 'D:/Repo', extraDirs: ['D:/Api'] });
});

test('nowa, pusta sesja pokazuje na środku zaproszenie do rozmowy, które znika po wysłaniu', async () => {
  const { tauri } = mockTauri();
  const state = makeState({ sessionId: 's1', model: 'Qwen3.8-27B', agent: true });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  expect(await screen.findByRole('heading', { name: 'Nowa sesja' })).toBeTruthy();
  expect(screen.getByText(/odpowie Qwen3.8-27B/)).toBeTruthy();
  expect(screen.getByText(/dołącz pliki/i)).toBeTruthy();
  expect(screen.getByText(/tryb agenta włączony/i)).toBeTruthy();
  await typeAndSend(null, 'hej');
  await waitFor(() => expect(screen.queryByRole('heading', { name: 'Nowa sesja' })).toBeNull());
});

test('pusta sesja bez połączenia pokazuje też kartę „Brak połączenia”', async () => {
  const { tauri } = mockTauri();
  tauri.testConnection = () =>
    Promise.resolve({
      ok: false,
      message: 'Serwer nie odpowiada',
      models: [],
      status: null,
      latencyMs: null,
    });
  const connection = new ConnectionModel(tauri);
  await connection.check();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1' }) },
      { provide: ConnectionModel, useValue: connection },
    ],
  });
  expect(await screen.findByRole('heading', { name: 'Nowa sesja' })).toBeTruthy();
  expect(await screen.findByText(/serwer nie odpowiada/i)).toBeTruthy();
});

/** MarkdownService that counts how often each text gets rendered. */
function countingMarkdown() {
  const real = new MarkdownService();
  const calls = new Map<string, number>();
  const svc = {
    render: (md: string) => {
      calls.set(md, (calls.get(md) ?? 0) + 1);
      return real.render(md);
    },
  };
  return { svc, calls };
}

test('wydajność: historia nie jest renderowana od nowa przy każdym fragmencie odpowiedzi', async () => {
  const { tauri, handlers } = mockTauri();
  const history = Array.from({ length: 20 }, (_, i) =>
    msg(i + 1, i % 2 ? 'assistant' : 'user', `**wiadomość ${i + 1}**`),
  );
  tauri.getMessages = () => Promise.resolve(history);
  const { svc, calls } = countingMarkdown();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1' }) },
      { provide: MarkdownService, useValue: svc },
    ],
  });
  await screen.findByText('wiadomość 20');
  await typeAndSend(null, 'dalej');
  for (let i = 0; i < 40; i++) {
    handlers.chunk?.({ sessionId: 's1', delta: `słowo${i} ` });
    await new Promise((r) => setTimeout(r, 2));
  }
  await screen.findByText(/słowo39/);
  for (const m of history) {
    expect(calls.get(m.content), m.content).toBe(1);
  }
});

test('wydajność: także rozmowa dłuższa niż pamięć podręczna nie jest renderowana od nowa przy pisaniu', async () => {
  const { tauri } = mockTauri();
  const history = Array.from({ length: 620 }, (_, i) =>
    msg(i + 1, i % 2 ? 'assistant' : 'user', `wiadomość nr ${i + 1}.`),
  );
  tauri.getMessages = () => Promise.resolve(history);
  const { svc, calls } = countingMarkdown();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1' }) },
      { provide: MarkdownService, useValue: svc },
    ],
  });
  await screen.findByText('wiadomość nr 620.');
  const input = screen.getByPlaceholderText(/napi/i) as HTMLTextAreaElement;
  for (const text of ['a', 'ab', 'abc']) {
    input.value = text;
    input.dispatchEvent(new Event('input'));
    await new Promise((r) => setTimeout(r, 20));
  }
  expect(Math.max(...calls.values())).toBe(1);
});

test('wydajność: gotowe akapity pisanej odpowiedzi zostają w oknie nietknięte', async () => {
  const { tauri, handlers } = mockTauri();
  const { svc, calls } = countingMarkdown();
  const { container } = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1' }) },
      { provide: MarkdownService, useValue: svc },
    ],
  });
  await typeAndSend(null, 'hej');
  handlers.chunk?.({ sessionId: 's1', delta: 'Pierwszy akapit.\n\nDrugi akapit.\n\nTrzeci' });
  const first = await screen.findByText('Pierwszy akapit.');
  for (let i = 0; i < 20; i++) {
    handlers.chunk?.({ sessionId: 's1', delta: ` słowo${i}` });
    await new Promise((r) => setTimeout(r, 10));
  }
  await screen.findByText(/słowo19/);
  expect(screen.getByText('Pierwszy akapit.')).toBe(first);
  expect(container.querySelectorAll('.msg.live .msg-content').length).toBe(1);
  expect([...calls.keys()].filter((md) => md.includes('Pierwszy akapit.')).length).toBe(1);
});

test('wydajność: fragmenty z jednej klatki trafiają do widoku jedną aktualizacją', async () => {
  const { tauri, handlers } = mockTauri();
  const { svc, calls } = countingMarkdown();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1' }) },
      { provide: MarkdownService, useValue: svc },
    ],
  });
  await typeAndSend(null, 'hej');
  // Real tokens arrive as separate IPC events a few ms apart (~120 tok/s).
  for (let i = 0; i < 60; i++) {
    handlers.chunk?.({ sessionId: 's1', delta: 'x' });
    await new Promise((r) => setTimeout(r, 1));
  }
  await screen.findByText('x'.repeat(60));
  const liveRenders = [...calls.keys()].filter((k) => /^x+$/.test(k)).length;
  expect(liveRenders).toBeLessThanOrEqual(25);
});

const report = {
  restored: [] as string[],
  already: [] as string[],
  conflicts: [] as string[],
  failed: [] as { path: string; error: string }[],
  copies: [] as string[],
  complete: true,
};

test('„Cofnij zmiany plików”: pliki zmienione później zostają, a cofnięcie ich wymaga drugiej decyzji', async () => {
  const { tauri } = mockTauri();
  let restored = false;
  tauri.getMessages = () =>
    Promise.resolve([
      msg(1, 'user', 'popraw'),
      {
        ...msg(2, 'assistant', 'Zmieniłem dwa pliki.'),
        checkpoint: { id: 'cp1', files: ['D:/repo/a.rs', 'D:/repo/b.rs'], restored },
      },
    ]);
  const calls: string[][] = [];
  tauri.restoreCheckpoint = (_sid, _id, force) => {
    calls.push(force);
    if (!force.length) {
      return Promise.resolve({
        ...report,
        restored: ['D:/repo/a.rs'],
        conflicts: ['D:/repo/b.rs'],
        complete: false,
      });
    }
    restored = true;
    return Promise.resolve({
      ...report,
      restored: ['D:/repo/b.rs'],
      already: ['D:/repo/a.rs'],
      copies: ['D:/repo/b.rs.lllm-copy-1'],
    });
  };
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1' }) },
    ],
  });
  (await screen.findByRole('button', { name: 'Cofnij zmiany plików (2)' })).click();
  (await screen.findByRole('button', { name: 'Przywróć pliki' })).click();
  const dialog = await screen.findByRole('dialog', { name: 'Pliki zmienione później' });
  expect(dialog.textContent).toContain('D:/repo/b.rs');
  expect(dialog.textContent).toContain('Cofnięto: D:/repo/a.rs');
  (await screen.findByRole('button', { name: 'Cofnij mimo to' })).click();
  await waitFor(() => expect(calls).toEqual([[], ['D:/repo/b.rs']]));
  expect(await screen.findByText(/D:\/repo\/b\.rs\.lllm-copy-1/)).toBeTruthy();
});

test('„Cofnij zmiany plików”: plik, którego nie dało się zapisać, jest wymieniony z powodem', async () => {
  const { tauri } = mockTauri();
  tauri.getMessages = () =>
    Promise.resolve([
      msg(1, 'user', 'popraw'),
      {
        ...msg(2, 'assistant', 'Zmieniłem.'),
        checkpoint: { id: 'cp1', files: ['D:/repo/a.rs'], restored: false },
      },
    ]);
  tauri.restoreCheckpoint = () =>
    Promise.resolve({
      ...report,
      failed: [{ path: 'D:/repo/a.rs', error: 'odmowa dostępu' }],
      complete: false,
    });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1' }) },
    ],
  });
  (await screen.findByRole('button', { name: 'Cofnij zmiany plików (1)' })).click();
  (await screen.findByRole('button', { name: 'Przywróć pliki' })).click();
  const alert = await screen.findByText(/odmowa dostępu/);
  expect(alert.textContent).toContain('D:/repo/a.rs');
  expect(screen.getByRole('button', { name: 'Cofnij zmiany plików (1)' })).toBeTruthy();
});

test('błąd odczytu historii nie czyści widocznej rozmowy i daje „Spróbuj ponownie”', async () => {
  const { tauri } = mockTauri();
  let fail = false;
  tauri.getMessages = () =>
    fail
      ? Promise.reject('database is locked')
      : Promise.resolve([msg(1, 'user', 'pytanie'), msg(2, 'assistant', 'odpowiedź')]);
  const state = makeState({ sessionId: 's1' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  expect(await screen.findByText('odpowiedź')).toBeTruthy();
  fail = true;
  state.setSessionId(null);
  state.setSessionId('s1');
  const alert = await screen.findByText(/Nie udało się odczytać historii/);
  expect(alert.textContent).toContain('database is locked');
  expect(screen.getByText('odpowiedź')).toBeTruthy();
  fail = false;
  screen.getByRole('button', { name: 'Spróbuj ponownie' }).click();
  await waitFor(() => expect(screen.queryByText(/Nie udało się odczytać historii/)).toBeNull());
});

test('błąd odczytu innej rozmowy nie zostawia na ekranie poprzedniej', async () => {
  const { tauri } = mockTauri();
  tauri.getMessages = (sid) =>
    sid === 's1'
      ? Promise.resolve([msg(1, 'user', 'pytanie'), msg(2, 'assistant', 'z pierwszej')])
      : Promise.reject('database is locked');
  const state = makeState({ sessionId: 's1' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  expect(await screen.findByText('z pierwszej')).toBeTruthy();
  state.setSessionId('s2');
  await screen.findByText(/Nie udało się odczytać historii/);
  expect(screen.queryByText('z pierwszej')).toBeNull();
});

test('„Cofnij zmiany plików” pod odpowiedzią agenta przywraca pliki po potwierdzeniu', async () => {
  const { tauri } = mockTauri();
  let restored = false;
  const reply = () => ({
    ...msg(2, 'assistant', 'Zmieniłem dwa pliki.'),
    checkpoint: { id: 'cp1', files: ['D:/repo/a.rs', 'D:/repo/b.rs'], restored },
  });
  tauri.getMessages = () => Promise.resolve([msg(1, 'user', 'popraw'), reply()]);
  const calls: [string, string, string[]][] = [];
  tauri.restoreCheckpoint = (sid, id, force) => {
    calls.push([sid, id, force]);
    restored = true;
    return Promise.resolve({ ...report, restored: ['D:/repo/a.rs', 'D:/repo/b.rs'] });
  };
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1' }) },
    ],
  });
  expect((await screen.findByText('2 pliki zmienione')).closest('.file-strip')).toBeTruthy();
  (await screen.findByRole('button', { name: 'Cofnij zmiany plików (2)' })).click();
  const dialog = await screen.findByRole('dialog');
  expect(dialog.textContent).toContain('D:/repo/b.rs');
  (await screen.findByRole('button', { name: 'Przywróć pliki' })).click();
  await waitFor(() => expect(calls).toEqual([['s1', 'cp1', []]]));
  expect(await screen.findByText('Zmiany plików cofnięte')).toBeTruthy();
  expect(screen.queryByRole('button', { name: /cofnij zmiany plików/i })).toBeNull();
});

test('tryb agenta: wywołanie narzędzia pisane tekstem nie pojawia się w strumieniu odpowiedzi', async () => {
  const { tauri, handlers } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen', agent: true }) },
    ],
  });
  await typeAndSend(document as unknown, 'Sprawdź plik');
  handlers.chunk?.({
    sessionId: 's1',
    delta: 'Sprawdzę plik. <tool_call>{"name": "read_file", "argum',
  });
  expect(await screen.findByText('Sprawdzę plik.')).toBeTruthy();
  expect(screen.queryByText(/tool_call|read_file/)).toBeNull();
});

test('„Pokaż zmiany” pod odpowiedzią agenta pokazuje diff każdego pliku', async () => {
  const { tauri } = mockTauri();
  tauri.getMessages = () =>
    Promise.resolve([
      msg(1, 'user', 'popraw'),
      {
        ...msg(2, 'assistant', 'Zmieniłem.'),
        checkpoint: { id: 'cp1', files: ['D:/repo/a.rs'], restored: false },
      },
    ]);
  const asked: [string, string][] = [];
  tauri.checkpointChanges = (sid, id) => {
    asked.push([sid, id]);
    return Promise.resolve([
      {
        path: 'D:/repo/a.rs',
        status: 'modified',
        added: 1,
        removed: 1,
        diff: ['@@ -1 +1 @@', '-stare', '+nowe'].join(String.fromCharCode(10)),
        hunks: [],
        since: 'clean',
        later: null,
        copy: null,
      },
    ]);
  };
  await render(ChatComponent, {
    deferBlockBehavior: DeferBlockBehavior.Playthrough,
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1' }) },
    ],
  });
  expect(await screen.findByText('1 plik zmieniony')).toBeTruthy();
  const show = await screen.findByRole('button', { name: 'Pokaż zmiany (1)' });
  show.click();
  expect(await screen.findByText(diffLine('+nowe'))).toBeTruthy();
  expect(asked).toEqual([['s1', 'cp1']]);
  expect(show.getAttribute('aria-expanded')).toBe('true');
  (await screen.findByRole('button', { name: 'Ukryj zmiany (1)' })).click();
  await waitFor(() => expect(screen.queryByText(diffLine('+nowe'))).toBeNull());
});

test('„Pokaż zmiany”: „Cofnij fragment” i „Cofnij plik” idą do backendu z sesją, punktem i plikiem', async () => {
  const { tauri } = mockTauri();
  const NL = String.fromCharCode(10);
  tauri.getMessages = () =>
    Promise.resolve([
      msg(1, 'user', 'popraw'),
      {
        ...msg(2, 'assistant', 'Zmieniłem.'),
        checkpoint: { id: 'cp1', files: ['D:/repo/a.rs'], restored: false },
      },
    ]);
  const hunk = {
    header: '@@ -1 +1 @@',
    diff: ['@@ -1 +1 @@', '-stare', '+nowe', ''].join(NL),
    added: 1,
    removed: 1,
  };
  const change = {
    path: 'D:/repo/a.rs',
    status: 'modified',
    added: 1,
    removed: 1,
    diff: hunk.diff,
    hunks: [hunk],
    since: 'clean',
    later: null,
    copy: null,
  };
  tauri.checkpointChanges = () => Promise.resolve([change]);
  const calls: (string | boolean)[][] = [];
  tauri.revertHunk = (...a: (string | boolean)[]) => {
    calls.push(['hunk', ...a]);
    return Promise.resolve({
      ...change,
      status: 'unchanged',
      added: 0,
      removed: 0,
      diff: null,
      hunks: [],
    });
  };
  tauri.revertFile = (...a: (string | boolean)[]) => {
    calls.push(['file', ...a]);
    return Promise.resolve({
      ...change,
      status: 'unchanged',
      added: 0,
      removed: 0,
      diff: null,
      hunks: [],
    });
  };
  await render(ChatComponent, {
    deferBlockBehavior: DeferBlockBehavior.Playthrough,
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1' }) },
    ],
  });
  (await screen.findByRole('button', { name: 'Pokaż zmiany (1)' })).click();
  (await screen.findByRole('button', { name: 'Cofnij fragment @@ -1 +1 @@' })).click();
  await waitFor(() =>
    expect(calls).toEqual([['hunk', 's1', 'cp1', 'D:/repo/a.rs', '@@ -1 +1 @@', false]]),
  );
  expect(await screen.findByText(/cofnięty — plik jak przed odpowiedzią/)).toBeTruthy();
});

test('streszczona rozmowa: separator przed pierwszą wiadomością po streszczeniu, treść po kliknięciu', async () => {
  const { tauri } = mockTauri();
  tauri.getMessages = () =>
    Promise.resolve([
      msg(1, 'user', 'stare'),
      msg(2, 'assistant', 'stara odp'),
      msg(3, 'user', 'nowe'),
      msg(4, 'assistant', 'nowa odp'),
    ]);
  tauri.sessionSummary = () =>
    Promise.resolve({ upto: 2, text: '- Ustalono indeks', createdAt: 1 });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1' }) },
    ],
  });
  const divider = await screen.findByRole('separator', { name: /streszczona dla modelu/i });
  const next = screen.getByText('nowe');
  expect(divider.compareDocumentPosition(next) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(
    divider.compareDocumentPosition(screen.getByText('stara odp')) &
      Node.DOCUMENT_POSITION_PRECEDING,
  ).toBeTruthy();
  expect(screen.queryByText('Ustalono indeks')).toBeNull();
  screen.getByRole('button', { name: 'Pokaż streszczenie' }).click();
  expect(await screen.findByText('Ustalono indeks')).toBeTruthy();
});

test('„Kompaktuj” streszcza rozmowę teraz; za krótka rozmowa daje komunikat', async () => {
  const { tauri } = mockTauri();
  tauri.getMessages = () =>
    Promise.resolve([
      msg(1, 'user', 'a'),
      msg(2, 'assistant', 'b'),
      msg(3, 'user', 'c'),
      msg(4, 'assistant', 'd'),
    ]);
  let result: { upto: number; text: string; createdAt: number } | null = null;
  const asked: [string, string][] = [];
  tauri.compactSession = (sid, model) => {
    asked.push([sid, model]);
    return Promise.resolve(result);
  };
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen' }) },
    ],
  });
  const compact = async () => {
    (await screen.findByRole('button', { name: /^zajęty kontekst/i })).click();
    const button = (await screen.findByRole('button', { name: /kompaktuj/i })) as HTMLButtonElement;
    await waitFor(() => expect(button.disabled).toBe(false));
    button.click();
  };
  await compact();
  expect(await screen.findByText(/za krótka/i)).toBeTruthy();
  expect(asked).toEqual([['s1', 'qwen']]);
  // the note is its own line above the bar (not squeezed between the chips) and can be closed
  const note = screen.getByText(/za krótka/i);
  expect(note.closest('.composer-bar')).toBeNull();
  (await screen.findByRole('button', { name: 'Zamknij komunikat' })).click();
  await waitFor(() => expect(screen.queryByText(/za krótka/i)).toBeNull());

  result = { upto: 2, text: 'S', createdAt: 1 };
  await compact();
  expect(await screen.findByRole('separator', { name: /streszczona dla modelu/i })).toBeTruthy();
});

test('wersje odpowiedzi: „‹ 2/2 ›” pod ostatnią odpowiedzią przełącza na poprzednią wersję', async () => {
  const { tauri } = mockTauri();
  let current = 2;
  tauri.getMessages = () =>
    Promise.resolve([
      msg(1, 'user', 'pytanie'),
      msg(2, 'assistant', current === 2 ? 'wersja B' : 'wersja A'),
    ]);
  tauri.replyVersions = () => Promise.resolve({ index: current, count: 2 });
  const switched: [string, number][] = [];
  tauri.switchReplyVersion = (sid, index) => {
    switched.push([sid, index]);
    current = index;
    return Promise.resolve('model-a');
  };
  const state = makeState({ sessionId: 's1', model: 'model-b' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  expect(await screen.findByText('2/2')).toBeTruthy();
  expect(
    (screen.getByRole('button', { name: 'Następna wersja' }) as HTMLButtonElement).disabled,
  ).toBe(true);
  screen.getByRole('button', { name: 'Poprzednia wersja' }).click();
  await waitFor(() => expect(switched).toEqual([['s1', 1]]));
  expect(await screen.findByText('wersja A')).toBeTruthy();
  expect(await screen.findByText('1/2')).toBeTruthy();
  // the conversation now uses the model that wrote the shown version
  expect(state.model()).toBe('model-a');
});

async function renderCompare(versions: { index: number; count: number } | null) {
  const mocks = mockTauri();
  const { tauri } = mocks;
  tauri.getMessages = () =>
    Promise.resolve([msg(1, 'user', 'Jak wczytać plik?'), msg(2, 'assistant', 'Odpowiedź B')]);
  tauri.replyVersions = () => Promise.resolve(versions);
  tauri.refreshModels = () => Promise.resolve(['model-b', 'model-c', 'model-a']);
  const rewinds: [string, number, string | null][] = [];
  tauri.rewindSession = (sid: string, id: number, text: string | null) => {
    rewinds.push([sid, id, text]);
    return Promise.resolve();
  };
  const switched: number[] = [];
  tauri.switchReplyVersion = (_sid: string, index: number) => {
    switched.push(index);
    return Promise.resolve('model-a');
  };
  tauri.replyVersionList = () =>
    Promise.resolve([
      {
        index: 1,
        current: false,
        model: 'model-a',
        content: 'Odpowiedź **A**',
        toolSteps: 0,
        stats: null,
        cancelled: false,
      },
      {
        index: 2,
        current: true,
        model: 'model-b',
        content: 'Odpowiedź B',
        toolSteps: 0,
        stats: null,
        cancelled: false,
      },
    ]);
  const state = makeState({ sessionId: 's1', model: 'model-b' });
  state.setSettings({ recentModels: ['model-d', 'model-b'] } as unknown as AppSettings);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await screen.findByText('Odpowiedź B');
  return { ...mocks, rewinds, switched, state };
}

test('„Porównaj”: inny model odpowiada na to samo pytanie jako nowa wersja, model rozmowy zostaje', async () => {
  const { calls, rewinds, state } = await renderCompare(null);
  const btn = await screen.findByRole('button', { name: 'Porównaj z innym modelem' });
  expect(btn.getAttribute('aria-haspopup')).toBe('menu');
  btn.click();
  const menu = await screen.findByRole('menu', { name: 'Odpowiedz też modelem' });
  const items = await waitFor(() => {
    const list = Array.from(menu.querySelectorAll('[role=menuitem]')).map((b) =>
      b.textContent?.trim(),
    );
    expect(list.length).toBeGreaterThan(0);
    return list;
  });
  // server models and recent ones, without the current model; no side-by-side view with one version
  expect(items).toEqual(['model-a', 'model-c', 'model-d']);
  (
    Array.from(menu.querySelectorAll('[role=menuitem]')).find((b) =>
      b.textContent?.includes('model-c'),
    ) as HTMLElement
  ).click();
  await waitFor(() => expect(calls.length).toBe(1));
  expect(rewinds).toEqual([['s1', 1, null]]);
  expect(calls[0]).toMatchObject({
    sessionId: 's1',
    message: 'Jak wczytać plik?',
    model: 'model-c',
    regenerate: true,
    compare: true,
  });
  expect(state.model()).toBe('model-b');
});

test('„Porównaj”: odpowiedź podpisana modelem, który ją napisał, nie modelem rozmowy', async () => {
  const { handlers, state } = await renderCompare(null);
  (await screen.findByRole('button', { name: 'Porównaj z innym modelem' })).click();
  (await screen.findByRole('menuitem', { name: 'model-c' })).click();
  await waitFor(() => expect(document.querySelector('.msg-assistant.live')).toBeTruthy());
  expect(document.querySelector('.msg-assistant.live')?.textContent).toContain('model-c');
  handlers.done?.({
    sessionId: 's1',
    fullText: 'Odpowiedź C',
    cancelled: false,
    reasoning: null,
    reasoningMs: null,
    stats: null,
  });
  const reply = (await screen.findByText('Odpowiedź C')).closest('.msg-assistant')!;
  expect(reply.textContent).toContain('model-c');
  expect(reply.textContent).not.toContain('model-b');
  expect(state.model()).toBe('model-b');
});

test('„Pokaż wersje obok siebie” otwiera porównanie; „Wybierz tę” pokazuje wersję i przełącza model', async () => {
  const { switched, state } = await renderCompare({ index: 2, count: 2 });
  (await screen.findByRole('button', { name: 'Porównaj z innym modelem' })).click();
  (await screen.findByRole('menuitem', { name: 'Pokaż wersje obok siebie' })).click();
  const dialog = await screen.findByRole('dialog', { name: 'Porównanie odpowiedzi' });
  expect(dialog.textContent).toContain('Na pytanie: „Jak wczytać plik?”');
  await waitFor(() => expect(dialog.querySelectorAll('section').length).toBe(2));
  expect(dialog.querySelectorAll('section')[0].querySelector('.body strong')?.textContent).toBe(
    'A',
  );
  screen.getByRole('button', { name: 'Wybierz tę' }).click();
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  expect(switched).toEqual([1]);
  await waitFor(() => expect(state.model()).toBe('model-a'));
});

test('licznik tokenów wpisywanej wiadomości (gdy serwer umie liczyć)', async () => {
  const { tauri } = mockTauri();
  tauri.countTokens = vi.fn((text: string) => Promise.resolve(text.split(' ').length * 2));
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1' }) },
    ],
  });
  const input = (await screen.findByPlaceholderText(/napi/i)) as HTMLTextAreaElement;
  input.value = 'ala ma kota';
  input.dispatchEvent(new Event('input'));
  expect(await screen.findByRole('button', { name: /kontekst.*\+ 6/i })).toBeTruthy();
  expect(tauri.countTokens).toHaveBeenCalledTimes(1);
});

test('na szerokim ekranie (2K) rozmowa i kompozytor tworzą jedną wyśrodkowaną kolumnę', async () => {
  const { tauri } = mockTauri();
  tauri.getMessages = () =>
    Promise.resolve([msg(1, 'user', 'Pytanie'), msg(2, 'assistant', 'Odpowiedź')]);
  const fixture = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  const host = fixture.fixture.nativeElement as HTMLElement;
  host.style.width = '2400px';
  host.style.height = '900px';
  await screen.findByText('Odpowiedź');
  const user = (await screen.findByText('Pytanie')).closest('.msg')!.getBoundingClientRect();
  const bot = screen.getByText('Odpowiedź').closest('.msg')!.getBoundingClientRect();
  const composer = document.querySelector('form.chat-composer')!.getBoundingClientRect();
  const hostBox = host.getBoundingClientRect();
  const center = hostBox.left + hostBox.width / 2;
  // user bubble on the right, assistant on the left — but of the same narrow column
  expect(user.right - bot.left).toBeLessThanOrEqual(900);
  expect(composer.width).toBeLessThanOrEqual(900);
  expect(Math.abs(composer.left + composer.width / 2 - center)).toBeLessThan(2);
  expect(Math.abs((bot.left + user.right) / 2 - center)).toBeLessThan(20);
});

test('przełącznik „Internet” w kompozytorze zapisuje ustawienie od razu', async () => {
  const { tauri } = mockTauri();
  const patches: unknown[] = [];
  tauri.saveSettings = (patch) => {
    patches.push(patch);
    return Promise.resolve({ agentEnabled: true, webSearch: true } as AppSettings);
  };
  const state = makeState({ sessionId: 's1', model: 'm', agent: true });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await openModes();
  const web = screen.getByRole('switch', { name: 'Internet' });
  expect(web.getAttribute('aria-checked')).toBe('false');
  web.click();
  await waitFor(() => expect(web.getAttribute('aria-checked')).toBe('true'));
  expect(patches).toEqual([{ webSearch: true }]);
  expect(state.settings()?.webSearch).toBe(true);
});

test('„Sterowanie komputerem” włącza sterowanie komputerem tylko w trybie agenta i zapisuje ustawienie', async () => {
  const { tauri } = mockTauri();
  const patches: unknown[] = [];
  tauri.saveSettings = (patch) => {
    patches.push(patch);
    return Promise.resolve({ agentEnabled: true, computerUse: true } as AppSettings);
  };
  const state = makeState({ sessionId: 's1', model: 'm' });
  state.setSettings({ agentEnabled: false, computerUse: false } as AppSettings);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await openModes();
  const computer = screen.getByRole('switch', { name: 'Sterowanie komputerem' });
  computer.click();
  expect(patches, 'agent off: no computer control').toEqual([]);
  choice(/^agent/i).click();
  await waitFor(() => expect(computer.getAttribute('aria-disabled')).toBe('false'));
  expect(computer.getAttribute('aria-checked')).toBe('false');
  computer.click();
  await waitFor(() => expect(computer.getAttribute('aria-checked')).toBe('true'));
  expect(patches).toEqual([{ computerUse: true }]);
});

test('sam internet (tryb agenta wyłączony) też wysyła przez chat_agent — model dostaje narzędzia sieciowe', async () => {
  const { tauri, calls, agentCalls } = mockTauri();
  const state = makeState({ sessionId: 's1', model: 'm' });
  state.setSettings({ agentEnabled: false, webSearch: true } as AppSettings);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await typeAndSend(document as unknown, 'Jaka jest pogoda?');
  await waitFor(() => expect(agentCalls.length).toBe(1));
  expect(calls.length).toBe(0);
});

test('włączona pamięć wysyła przez chat_agent — model może zapisać notatkę (remember)', async () => {
  const { tauri, calls, agentCalls } = mockTauri();
  const state = makeState({ sessionId: 's1', model: 'm' });
  state.setSettings({ agentEnabled: false, webSearch: false, memoryEnabled: true } as AppSettings);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await typeAndSend(document as unknown, 'Zapamiętaj, że mój kot to Filemon');
  await waitFor(() => expect(agentCalls.length).toBe(1));
  expect(calls.length).toBe(0);
});

test('link w odpowiedzi modelu otwiera się w przeglądarce, a nie w oknie aplikacji', async () => {
  const { tauri } = mockTauri();
  const opened: string[] = [];
  tauri.openUrl = (url) => {
    opened.push(url);
    return Promise.resolve();
  };
  tauri.getMessages = () =>
    Promise.resolve([
      msg(1, 'user', 'Gdzie?'),
      msg(2, 'assistant', 'Zobacz [dokumentację](https://tauri.app/start/).'),
    ]);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  const link = await screen.findByRole('link', { name: 'dokumentację' });
  const click = new MouseEvent('click', { bubbles: true, cancelable: true });
  link.dispatchEvent(click);
  expect(click.defaultPrevented).toBe(true);
  expect(opened).toEqual(['https://tauri.app/start/']);
});

test('pod odpowiedzią z internetu są źródła; kliknięcie otwiera stronę w przeglądarce', async () => {
  const { tauri } = mockTauri();
  const opened: string[] = [];
  tauri.openUrl = (url) => {
    opened.push(url);
    return Promise.resolve();
  };
  const tool = (id: number, name: string, content: string): Message => ({
    ...msg(id, 'tool', content),
    toolName: name,
  });
  tauri.getMessages = () =>
    Promise.resolve([
      msg(1, 'user', 'Co nowego w Tauri?'),
      { ...msg(2, 'assistant', ''), toolCalls: '[]' },
      tool(3, 'web_search', '1. Tauri 2 – start\nhttps://tauri.app/start/\nopis'),
      tool(4, 'fetch_url', 'https://tauri.app/start/\n\ntreść'),
      msg(5, 'assistant', 'Tauri 2 jest stabilne.'),
      msg(6, 'user', 'Dzięki'),
      msg(7, 'assistant', 'Proszę.'),
    ]);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  const answer = (await screen.findByText('Tauri 2 jest stabilne.')).closest('.msg')!;
  const sources = answer.querySelector('.msg-sources')!;
  expect(sources.textContent).toContain('Źródła');
  const chip = sources.querySelector('button.source') as HTMLButtonElement;
  expect(chip.textContent?.trim()).toBe('tauri.app');
  expect(chip.title).toContain('Tauri 2 – start');
  chip.click();
  expect(opened).toEqual(['https://tauri.app/start/']);
  // a reply without web tools has no sources row
  expect(screen.getByText('Proszę.').closest('.msg')!.querySelector('.msg-sources')).toBeNull();
});

test('wiersz akcji pod odpowiedzią: przyciski i statystyki w jednej linii (wyśrodkowane w pionie)', async () => {
  const { tauri } = mockTauri();
  tauri.getMessages = () =>
    Promise.resolve([
      msg(1, 'user', 'q'),
      {
        ...msg(2, 'assistant', 'odp'),
        stats: {
          promptTokens: 1,
          completionTokens: 311,
          firstTokenMs: 500,
          genMs: 2783,
          hitLimit: false,
        },
      },
    ]);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  const row = (await screen.findByText(/311 tokenów/)).closest('.msg-actions')!;
  const mid = (el: Element) => {
    const r = el.getBoundingClientRect();
    return r.top + r.height / 2;
  };
  const stats = row.querySelector('.msg-stats')!;
  for (const b of Array.from(row.querySelectorAll('button'))) {
    expect(Math.abs(mid(b) - mid(stats)), b.textContent ?? '').toBeLessThanOrEqual(1);
  }
});

async function typeKey(text: string, init: KeyboardEventInit = {}): Promise<void> {
  const input = (await screen.findByPlaceholderText(/napi/i)) as HTMLTextAreaElement;
  input.value = text;
  input.dispatchEvent(new Event('input'));
  input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', cancelable: true, ...init }));
}

const done = (sessionId: string, fullText: string, cancelled = false) =>
  ({
    sessionId,
    fullText,
    cancelled,
    reasoning: null,
    reasoningMs: null,
    stats: null,
  }) as StreamDonePayload;

test('Enter w trakcie odpowiedzi dodaje wiadomość do kolejki; po odpowiedzi kolejka wysyła się sama', async () => {
  const { tauri, calls, handlers } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  await typeAndSend(document as unknown, 'Pierwsze pytanie');
  await waitFor(() => expect(calls.length).toBe(1));
  await typeKey('popraw też testy');
  await typeKey('i README');
  await waitFor(() => expect(screen.getAllByText(/w kolejce/i).length).toBe(2));
  expect(((await screen.findByPlaceholderText(/napi/i)) as HTMLTextAreaElement).value).toBe('');
  expect(calls.length).toBe(1);

  handlers.done?.(done('s1', 'Odpowiedź'));
  await waitFor(() => expect(calls.length).toBe(2));
  expect(calls[1].message).toBe('popraw też testy\n\ni README');
  await waitFor(() => expect(screen.queryAllByText(/w kolejce/i).length).toBe(0));
});

async function attachDuringReply(name: string): Promise<void> {
  const picker = document.querySelector('input[type=file]') as HTMLInputElement;
  picker.files = filesOf(new File(['abcd'], name, { type: 'image/png' }));
  picker.dispatchEvent(new Event('change'));
  await waitFor(() =>
    expect(document.querySelector('.chat-composer app-attachment-chip')).toBeTruthy(),
  );
  await new Promise((r) => setTimeout(r, 20)); // inspect_attachment answered
}

test('zdjęcie dołączone do wiadomości w kolejce idzie razem z nią po odpowiedzi', async () => {
  const { tauri, calls, handlers } = attachTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  await typeAndSend(document as unknown, 'Pierwsze pytanie');
  await waitFor(() => expect(calls.length).toBe(1));
  await attachDuringReply('foto.png');
  await typeKey('co jest na zdjęciu?');
  expect(await screen.findByText(/w kolejce/i)).toBeTruthy();
  expect(screen.getByText(/1 plik/), 'the queue row says it carries a file').toBeTruthy();
  expect(
    document.querySelector('.chat-composer app-attachment-chip'),
    'the file left the composer with the message',
  ).toBeNull();

  handlers.done?.(done('s1', 'Odpowiedź'));
  await waitFor(() => expect(calls.length).toBe(2));
  const req = calls[1] as { message: string; attachments?: { name: string }[] };
  expect(req.message).toBe('co jest na zdjęciu?');
  expect(req.attachments?.map((a) => a.name)).toEqual(['foto.png']);
});

test('Zatrzymaj z kolejką: plik z kolejki wraca do kompozytora razem z tekstem', async () => {
  const { tauri, calls, handlers } = attachTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  await typeAndSend(document as unknown, 'Pytanie');
  await waitFor(() => expect(calls.length).toBe(1));
  await attachDuringReply('foto.png');
  await typeKey('opisz');
  (await screen.findByRole('button', { name: /zatrzymaj/i })).click();
  handlers.done?.(done('s1', 'Częściowa', true));
  await waitFor(() =>
    expect(document.querySelector('.chat-composer app-attachment-chip')?.textContent).toContain(
      'foto.png',
    ),
  );
  expect(calls.length).toBe(1);
});

test('Ctrl+Enter z plikiem w trybie agenta: przerywa pracę i wysyła wiadomość z plikiem', async () => {
  const { tauri, handlers, steers, cancels } = attachTauri();
  const agentCalls: { message: string; attachments?: { name: string }[] }[] = [];
  tauri.chatAgent = (req) => {
    agentCalls.push(req as never);
    return Promise.resolve();
  };
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm', agent: true }) },
    ],
  });
  await typeAndSend(document as unknown, 'Zadanie');
  await waitFor(() => expect(agentCalls.length).toBe(1));
  await attachDuringReply('schemat.png');
  await typeKey('zrób to według tego', { ctrlKey: true });
  await waitFor(() => expect(cancels).toEqual(['s1']));
  expect(steers).toEqual([]);
  handlers.done?.(done('s1', '', true));
  await waitFor(() => expect(agentCalls.length).toBe(2));
  expect(agentCalls[1].message).toBe('zrób to według tego');
  expect(agentCalls[1].attachments?.map((a) => a.name)).toEqual(['schemat.png']);
});

test('„Przekaż agentowi” przy wiadomości w kolejce: agent dostaje ją bez przerywania pracy', async () => {
  const { tauri, agentCalls, handlers, steers, cancels } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm', agent: true }) },
    ],
  });
  await typeAndSend(document as unknown, 'Zrób porządek w plikach');
  await waitFor(() => expect(agentCalls.length).toBe(1));
  await typeKey('użyj folderu Dane');
  (await screen.findByRole('button', { name: 'Przekaż agentowi' })).click();
  await waitFor(() => expect(steers).toEqual([['s1', 'użyj folderu Dane']]));
  expect(await screen.findByText(/do agenta/i)).toBeTruthy();
  expect(cancels).toEqual([]);

  handlers.steered?.({ sessionId: 's1', count: 1 });
  await waitFor(() => expect(screen.queryByText(/do agenta/i)).toBeNull());
  handlers.done?.(done('s1', 'Gotowe'));
  await new Promise((r) => setTimeout(r, 50));
  expect(agentCalls.length).toBe(1);
});

test('agent nie przyjął wiadomości (praca się kończyła) — zostaje w kolejce i idzie po odpowiedzi', async () => {
  const { tauri, agentCalls, handlers } = mockTauri();
  tauri.steerChat = () => Promise.resolve(false);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm', agent: true }) },
    ],
  });
  await typeAndSend(document as unknown, 'Zadanie');
  await waitFor(() => expect(agentCalls.length).toBe(1));
  await typeKey('dopisek');
  (await screen.findByRole('button', { name: 'Przekaż agentowi' })).click();
  expect(await screen.findByText(/w kolejce/i)).toBeTruthy();
  handlers.done?.(done('s1', 'Gotowe'));
  await waitFor(() => expect(agentCalls.length).toBe(2));
  expect(agentCalls[1].message).toBe('dopisek');
});

test('Ctrl+Enter w zwykłym czacie przerywa odpowiedź i od razu wysyła wiadomość', async () => {
  const { tauri, calls, cancels, handlers } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  await typeAndSend(document as unknown, 'Długie pytanie');
  await waitFor(() => expect(calls.length).toBe(1));
  await typeKey('jednak krócej', { ctrlKey: true });
  await waitFor(() => expect(cancels).toEqual(['s1']));
  handlers.done?.(done('s1', 'Częściowa', true));
  await waitFor(() => expect(calls.length).toBe(2));
  expect(calls[1].message).toBe('jednak krócej');
});

test('„Wyślij teraz” (agent): przerywa pracę i od razu wysyła tę wiadomość; pozostałe czekają dalej', async () => {
  const { tauri, agentCalls, handlers, steers, cancels } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm', agent: true }) },
    ],
  });
  await typeAndSend(document as unknown, 'Zadanie');
  await waitFor(() => expect(agentCalls.length).toBe(1));
  await typeKey('to może poczekać');
  await typeKey('to jest pilne');
  const now = () => screen.getAllByRole('button', { name: 'Wyślij teraz' });
  await waitFor(() => expect(now().length).toBe(2));
  now()[1].click();
  await waitFor(() => expect(cancels).toEqual(['s1']));
  expect(steers).toEqual([]);
  handlers.done?.(done('s1', 'Częściowa', true));
  await waitFor(() => expect(agentCalls.length).toBe(2));
  expect((agentCalls[1] as { message: string }).message).toBe('to jest pilne');
  // The other one goes out after the reply to the urgent one.
  await waitFor(() => expect(now().length).toBe(1));
  handlers.done?.(done('s1', 'Gotowe'));
  await waitFor(() => expect(agentCalls.length).toBe(3));
  expect((agentCalls[2] as { message: string }).message).toBe('to może poczekać');
});

test('„Wyślij teraz” działa także, gdy odpowiedź jest już zatrzymywana', async () => {
  const { tauri, agentCalls, handlers, cancels } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm', agent: true }) },
    ],
  });
  await typeAndSend(document as unknown, 'Zadanie');
  await waitFor(() => expect(agentCalls.length).toBe(1));
  await typeKey('to jest pilne');
  (await screen.findByRole('button', { name: /zatrzymaj/i })).click();
  await waitFor(() => expect(cancels).toEqual(['s1']));
  (await screen.findByRole('button', { name: 'Wyślij teraz' })).click();
  handlers.done?.(done('s1', '', true));
  await waitFor(() => expect(agentCalls.length).toBe(2));
  expect(cancels).toEqual(['s1']);
});

test('„Wyślij teraz” w zwykłym czacie przerywa odpowiedź i wysyła wiadomość z kolejki', async () => {
  const { tauri, calls, cancels, handlers } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  await typeAndSend(document as unknown, 'Długie pytanie');
  await waitFor(() => expect(calls.length).toBe(1));
  await typeKey('jednak krócej');
  (await screen.findByRole('button', { name: 'Wyślij teraz' })).click();
  await waitFor(() => expect(cancels).toEqual(['s1']));
  handlers.done?.(done('s1', 'Częściowa', true));
  await waitFor(() => expect(calls.length).toBe(2));
  expect(calls[1].message).toBe('jednak krócej');
});

test('„Wyślij teraz” przy wiadomości z plikiem (agent): wysyła ją z plikiem; agentowi w locie pliku nie przekaże', async () => {
  const { tauri, handlers, steers, cancels } = attachTauri();
  const agentCalls: { message: string; attachments?: { name: string }[] }[] = [];
  tauri.chatAgent = (req) => {
    agentCalls.push(req as never);
    return Promise.resolve();
  };
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm', agent: true }) },
    ],
  });
  await typeAndSend(document as unknown, 'Zadanie');
  await waitFor(() => expect(agentCalls.length).toBe(1));
  await attachDuringReply('schemat.png');
  await typeKey('według tego');
  expect(await screen.findByText(/w kolejce/i)).toBeTruthy();
  expect(screen.queryByRole('button', { name: 'Przekaż agentowi' })).toBeNull();
  (await screen.findByRole('button', { name: 'Wyślij teraz' })).click();
  await waitFor(() => expect(cancels).toEqual(['s1']));
  expect(steers).toEqual([]);
  handlers.done?.(done('s1', '', true));
  await waitFor(() => expect(agentCalls.length).toBe(2));
  expect(agentCalls[1].attachments?.map((a) => a.name)).toEqual(['schemat.png']);
});

test('Zatrzymaj (Esc) z kolejką: nic nie wysyła, wiadomości wracają do pola tekstowego', async () => {
  const { tauri, calls, handlers } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  await typeAndSend(document as unknown, 'Pytanie');
  await waitFor(() => expect(calls.length).toBe(1));
  await typeKey('w kolejce czeka');
  (await screen.findByRole('button', { name: /zatrzymaj/i })).click();
  handlers.done?.(done('s1', 'Częściowa', true));
  const input = (await screen.findByPlaceholderText(/napi/i)) as HTMLTextAreaElement;
  await waitFor(() => expect(input.value).toBe('w kolejce czeka'));
  expect(calls.length).toBe(1);
});

test('wiadomość można usunąć z kolejki', async () => {
  const { tauri, calls, handlers } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  await typeAndSend(document as unknown, 'Pytanie');
  await waitFor(() => expect(calls.length).toBe(1));
  await typeKey('niepotrzebne');
  (await screen.findByRole('button', { name: /usuń z kolejki/i })).click();
  await waitFor(() => expect(screen.queryByText(/w kolejce/i)).toBeNull());
  handlers.done?.(done('s1', 'Odp'));
  await new Promise((r) => setTimeout(r, 50));
  expect(calls.length).toBe(1);
});

test('„Zapytanie” pod odpowiedzią otwiera inspektor zapytań sesji; trwające zapytanie odświeża się samo', async () => {
  const { tauri } = mockTauri();
  tauri.getMessages = () =>
    Promise.resolve([msg(1, 'user', 'pytanie'), msg(2, 'assistant', 'odpowiedź')]);
  const base = {
    id: 7,
    sessionId: 's1',
    kind: 'agent',
    step: 1,
    atMs: 1,
    url: 'http://h:5000/v1/chat/completions',
    request: '{ "model": "qwen" }',
    status: null,
    error: null,
    stats: null,
    finishReason: null,
    response: null,
  };
  let done = false;
  const asked: string[] = [];
  tauri.requestLog = (sid: string) => {
    asked.push(sid);
    return Promise.resolve([
      {
        ...base,
        done,
        state: done ? ('completed' as const) : ('running' as const),
        response: done ? 'gotowe' : null,
        status: done ? 200 : null,
      },
    ]);
  };
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen' }) },
    ],
  });
  (await screen.findByRole('button', { name: /zapytanie wysłane do modelu/i })).click();
  const dialog = await screen.findByRole('dialog', { name: 'Inspektor zapytań' });
  expect(asked[0]).toBe('s1');
  expect(screen.getByRole('option').getAttribute('aria-label')).toContain('czeka na odpowiedź');
  done = true;
  await waitFor(
    () => expect(screen.getByRole('option').getAttribute('aria-label')).toContain('bez liczników'),
    { timeout: 3000 },
  );
  expect(dialog.textContent).toContain('200');
  screen.getByRole('button', { name: 'Zamknij' }).click();
  await waitFor(() =>
    expect(screen.queryByRole('dialog', { name: 'Inspektor zapytań' })).toBeNull(),
  );
  const calls = asked.length;
  await new Promise((r) => setTimeout(r, 1300));
  expect(asked.length, 'no polling after closing').toBe(calls);
});

test('Esc przy otwartym inspektorze zamyka tylko inspektor, odpowiedź trwa dalej', async () => {
  const { tauri, cancels } = mockTauri();
  tauri.getMessages = () => Promise.resolve([msg(1, 'user', 'a'), msg(2, 'assistant', 'b')]);
  tauri.requestLog = () => Promise.resolve([]);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen' }) },
    ],
  });
  (await screen.findByRole('button', { name: /zapytanie wysłane do modelu/i })).click();
  await screen.findByRole('dialog', { name: 'Inspektor zapytań' });
  await typeAndSend(document as unknown, 'Pytanie');
  await screen.findByRole('button', { name: /zatrzymaj/i });
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
  await waitFor(() =>
    expect(screen.queryByRole('dialog', { name: 'Inspektor zapytań' })).toBeNull(),
  );
  expect(cancels).toEqual([]);
});

test('„Rozgałęź” pod odpowiedzią tworzy gałąź rozmowy i od razu ją otwiera', async () => {
  const { tauri } = mockTauri();
  tauri.getMessages = (id: string) =>
    Promise.resolve(
      id === 's1'
        ? [msg(1, 'user', 'pytanie'), msg(2, 'assistant', 'odpowiedź')]
        : [msg(9, 'user', 'pytanie')],
    );
  const forked: [string, number][] = [];
  tauri.forkSession = (sessionId: string, messageId: number) => {
    forked.push([sessionId, messageId]);
    return Promise.resolve({
      id: 'f1',
      title: 'x · gałąź',
      createdAt: 1,
      updatedAt: 1,
      projectDir: 'D:/Dane',
      model: 'gemma',
      agent: false,
    });
  };
  const state = makeState({ sessionId: 's1', model: 'qwen' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  (await screen.findByRole('button', { name: /rozgałęź/i })).click();
  await waitFor(() => expect(state.sessionId()).toBe('f1'));
  expect(forked).toEqual([['s1', 2]]);
  expect(state.newSession()?.id).toBe('f1');
  expect(state.project()).toBe('D:/Dane');
  expect(state.model()).toBe('gemma');
  expect(state.sessionAgent()).toBe(false);
});

test('tryb „Agent”: domyślnie z ustawień, przełączenie zapisuje tryb tej sesji i decyduje o chat_agent', async () => {
  const { tauri, calls, agentCalls } = mockTauri();
  const saved: [string, boolean | null][] = [];
  tauri.setSessionAgent = (sessionId: string, agent: boolean | null) => {
    saved.push([sessionId, agent]);
    return Promise.resolve();
  };
  const state = makeState({ sessionId: 's1', model: 'm', agent: true });
  const fixture = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  const chip = await openModes();
  expect(isChosen(/^agent/i)).toBe(true);
  choice(/^czat/i).click();
  await waitFor(() => expect(isChosen(/^czat/i)).toBe(true));
  expect(chip.textContent).toContain('Czat');
  expect(saved).toEqual([['s1', false]]);
  expect(state.sessionPatch()).toEqual({ sessionId: 's1', patch: { agent: false } });
  state.setSettings({ agentEnabled: true, memoryEnabled: false, webSearch: false } as AppSettings);
  await typeAndSend(fixture, 'cześć');
  await waitFor(() => expect(calls.length).toBe(1));
  expect(agentCalls.length).toBe(0);
});

async function typeAt(text: string): Promise<HTMLTextAreaElement> {
  const input = (await screen.findByPlaceholderText(/napi/i)) as HTMLTextAreaElement;
  input.value = text;
  input.setSelectionRange(text.length, text.length);
  input.dispatchEvent(new Event('input'));
  return input;
}

test('„/” na początku wiadomości pokazuje zapisane prompty; ↓ i Enter wstawia treść zamiast wysyłać', async () => {
  const { tauri, calls } = mockTauri();
  const state = makeState({ sessionId: 's1', model: 'm' });
  state.setSettings({
    prompts: [
      { name: 'recenzja', text: 'Przejrzyj kod.' },
      { name: 'testy', text: 'Napisz testy.' },
    ],
  } as AppSettings);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  const input = await typeAt('/');
  const list = await screen.findByRole('listbox', { name: /prompty/i });
  // the two saved ones and the built-in /init
  expect(list.querySelectorAll('[role="option"]')).toHaveLength(3);
  input.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', cancelable: true }));
  input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', cancelable: true }));
  await waitFor(() => expect(input.value).toBe('Napisz testy.'));
  expect(calls).toHaveLength(0);
  expect(screen.queryByRole('listbox')).toBeNull();
  await typeAt('/nic-takiego');
  expect(await screen.findByText(/brak pasujących promptów/i)).toBeTruthy();
  input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }));
  await waitFor(() => expect(screen.queryByRole('listbox')).toBeNull());
});

test('/init jest wbudowane: wstawia polecenie opisania projektu i mówi, czego brakuje, żeby zadziałało', async () => {
  const { tauri } = mockTauri();
  const state = makeState({ sessionId: null, model: 'm', agent: false });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  const input = await typeAt('/ini');
  await screen.findByRole('option', { name: /\/init/ });
  input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', cancelable: true }));
  await waitFor(() => expect(input.value).toMatch(/AGENTS\.md/));
  expect(await screen.findByText(/\/init.*wybierz projekt/i)).toBeTruthy();
  state.project.set('D:/repo');
  expect(await screen.findByText(/\/init.*włącz agenta/i)).toBeTruthy();
  state.sessionAgent.set(true);
  state.sessionReadOnly.set(true);
  expect(await screen.findByText(/\/init.*wyłącz.*tylko odczyt/i)).toBeTruthy();
  state.sessionReadOnly.set(false);
  await waitFor(() => expect(screen.queryByText(/^\/init/)).toBeNull());
});

test('folder .agents projektu: przełącznik wyłącza skill, a wyłączony znika spod „/”', async () => {
  const { tauri } = mockTauri();
  const skill = (enabled: boolean): KitItem => ({
    kind: 'skill',
    name: 'pdf',
    description: 'Wypełnia PDF',
    path: '.agents/skills/pdf/SKILL.md',
    text: '',
    enabled,
  });
  let on = true;
  const saved: unknown[] = [];
  tauri.projectKit = () => Promise.resolve([skill(on)]);
  tauri.setProjectKit = (dir: string, path: string, enabled: boolean) => {
    saved.push([dir, path, enabled]);
    on = enabled;
    return Promise.resolve([skill(on)]);
  };
  const state = makeState({ sessionId: 's1', model: 'm' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  (await screen.findByRole('button', { name: 'Foldery projektu' })).click();
  expect(screen.queryByRole('button', { name: /folder .agents/i })).toBeNull();
  state.project.set('D:/repo');
  const chip = await screen.findByRole('button', { name: /folder .agents.*1 z 1/i });
  const input = await typeAt('/pd');
  (await screen.findByRole('option', { name: /\/pdf/ })).dispatchEvent(
    new MouseEvent('mousedown', { bubbles: true, cancelable: true }),
  );
  await waitFor(() => expect(input.value).toContain('@.agents/skills/pdf/SKILL.md '));
  chip.click();
  (await screen.findByRole('switch', { name: 'pdf' })).click();
  await waitFor(() => expect(saved).toEqual([['D:/repo', '.agents/skills/pdf/SKILL.md', false]]));
  await screen.findByRole('button', { name: /folder .agents.*0 z 1/i });
  await typeAt('/pd');
  expect(await screen.findByText(/brak pasujących promptów/i)).toBeTruthy();
});

test('„@” w projekcie podpowiada pliki z folderu projektu; klik wstawia @ścieżkę', async () => {
  const { tauri } = mockTauri();
  const asked: [string[], string][] = [];
  tauri.projectFiles = (dirs: string[], query: string) => {
    asked.push([dirs, query]);
    return Promise.resolve(['src/agent.rs', 'docs/agent.md']);
  };
  const state = makeState({ sessionId: 's1', model: 'm' });
  state.project.set('D:/repo');
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  const input = await typeAt('Zobacz @ag');
  const option = await screen.findByRole('option', { name: /src\/agent\.rs/ });
  expect(asked.at(-1)).toEqual([['D:/repo'], 'ag']);
  option.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true }));
  await waitFor(() => expect(input.value).toBe('Zobacz @src/agent.rs '));
});

test('„@” bez projektu: podpowiedź, żeby wybrać projekt', async () => {
  const { tauri } = mockTauri();
  tauri.projectFiles = vi.fn(() => Promise.resolve([]));
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  await typeAt('@');
  expect(await screen.findByText(/wybierz projekt, żeby wstawiać pliki/i)).toBeTruthy();
  expect(tauri.projectFiles).not.toHaveBeenCalled();
});

test('wybór „Myślenie” w menu trybu zapisuje poziom rozumowania dla kolejnych wiadomości', async () => {
  const { tauri } = mockTauri();
  const saved: unknown[] = [];
  tauri.saveSettings = (p: unknown) => {
    saved.push(p);
    return Promise.resolve({
      reasoningEffort: (p as { reasoningEffort: string }).reasoningEffort,
    } as AppSettings);
  };
  const state = makeState({ sessionId: 's1', model: 'm' });
  state.setSettings({ reasoningEffort: '' } as AppSettings);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  const chip = await openModes();
  const levels = within(screen.getByRole('radiogroup', { name: 'Myślenie' }));
  expect(levels.getAllByRole('radio').map((i) => i.textContent?.trim())).toEqual([
    'auto',
    'none',
    'low',
    'medium',
    'high',
  ]);
  expect(isChosen('auto')).toBe(true);
  choice('high').click();
  await waitFor(() => expect(saved).toEqual([{ reasoningEffort: 'high' }]));
  expect(isChosen('high')).toBe(true);
  expect(chip.textContent).toContain('high');
  expect(state.settings()?.reasoningEffort).toBe('high');
});

test('„Wyślij” to ikona (mieści się obok chipów), z nazwą dla czytników ekranu i dymkiem', async () => {
  const { tauri } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  const send = (await screen.findByRole('button', { name: 'Wyślij' })) as HTMLButtonElement;
  expect(send.textContent?.trim()).toBe('');
  expect(send.querySelector('svg')).not.toBeNull();
  expect(send.title).toMatch(/enter/i);
});

test('„Myślenie” pokazuje poziomy z listy modelu; „Dostosuj listę…” otwiera ustawienia', async () => {
  const { tauri } = mockTauri();
  const navigate = vi.fn(() => Promise.resolve(true));
  const state = makeState({ sessionId: 's1', model: 'gpt-oss-20b' });
  state.setSettings({
    reasoningEffort: 'high',
    modelEfforts: [{ model: 'gpt-oss*', levels: ['low', 'xhigh'] }],
  } as unknown as AppSettings);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
      { provide: Router, useValue: { navigate } },
    ],
  });
  await openModes();
  const levels = within(screen.getByRole('radiogroup', { name: 'Myślenie' }));
  expect(levels.getAllByRole('radio').map((i) => i.textContent?.trim())).toEqual([
    'auto',
    'low',
    'xhigh',
  ]);
  expect(isChosen('auto'), 'high is not offered for this model').toBe(true);
  screen.getByRole('button', { name: 'Dostosuj listę…' }).click();
  expect(state.settingsSection()).toBe('thinking');
  expect(state.settings()?.reasoningEffort).toBe('high');
});

test('błąd odpowiedzi przy „połączono” od razu sprawdza połączenie (utrata startuje ponawianie)', async () => {
  const { tauri, handlers } = mockTauri();
  tauri.testConnection = vi.fn(() =>
    Promise.resolve({
      ok: false,
      message: 'Nie można połączyć się z serwerem',
      models: [],
      status: null,
      latencyMs: null,
    }),
  );
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  const connection = TestBed.inject(ConnectionModel);
  connection.status.set({
    ok: true,
    message: 'Połączono',
    models: ['m'],
    status: 200,
    latencyMs: 5,
  });
  await typeAndSend(document as unknown, 'Pytanie');
  handlers.err?.({ sessionId: 's1', message: 'error sending request' });
  await waitFor(() => expect(tauri.testConnection).toHaveBeenCalled());
  await waitFor(() => expect(connection.state()).toBe('error'));
  connection.setRetry(0, 0);
  await connection.check();
});

test('procesy w tle sesji: chip w kompozytorze, odświeżenie po start_process, Zatrzymaj', async () => {
  const { tauri, handlers } = mockTauri();
  const dev: ProcessInfo = {
    id: 'p1',
    command: 'npm run dev',
    cwd: null,
    running: true,
    exitCode: null,
    elapsedMs: 5000,
    lastLine: 'ready',
  };
  let list: ProcessInfo[] = [];
  const asked: string[] = [];
  const stopped: [string, string][] = [];
  tauri.sessionProcesses = (sid: string) => {
    asked.push(sid);
    return Promise.resolve(list);
  };
  tauri.stopProcess = (sid: string, id: string) => {
    stopped.push([sid, id]);
    list = [{ ...dev, running: false, exitCode: 1 }];
    return Promise.resolve();
  };
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen', agent: true }) },
    ],
  });
  await waitFor(() => expect(asked).toContain('s1'));
  expect(screen.queryByRole('button', { name: /procesy w tle/i })).toBeNull();

  list = [dev];
  handlers.tool!({
    sessionId: 's1',
    callId: 'c1',
    name: 'start_process',
    arguments: '{}',
    status: 'done',
    step: 1,
    maxSteps: 0,
  } as AgentToolPayload);
  const chip = await screen.findByRole('button', { name: 'Procesy w tle: 1 działa' });
  chip.click();
  (await screen.findByRole('button', { name: 'Zatrzymaj npm run dev' })).click();
  await waitFor(() => expect(stopped).toEqual([['s1', 'p1']]));
  await screen.findByRole('button', { name: 'Procesy w tle: 1 zakończony' });
});

test('plan agenta nad kompozytorem tylko w trakcie pracy; update_plan bez osobnych kart', async () => {
  const { tauri, handlers } = mockTauri();
  const planCall = (id: string, items: unknown) =>
    JSON.stringify([
      {
        id,
        type: 'function',
        function: { name: 'update_plan', arguments: JSON.stringify({ items }) },
      },
    ]);
  tauri.getMessages = () =>
    Promise.resolve([
      msg(1, 'user', 'zrób to'),
      {
        ...msg(2, 'assistant', ''),
        toolCalls: planCall('c1', [
          { text: 'Krok A', status: 'in_progress' },
          { text: 'Krok B', status: 'pending' },
        ]),
      },
      { ...msg(3, 'tool', 'Plan zapisany'), toolCallId: 'c1', toolName: 'update_plan' },
      msg(4, 'assistant', 'Gotowe.'),
    ]);
  const { container } = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen', agent: true }) },
    ],
  });
  await screen.findByText('Gotowe.');
  expect(
    screen.queryByRole('region', { name: 'Plan agenta' }),
    'the reply ended: its plan (never ticked off by the model) is not left hanging',
  ).toBeNull();
  expect(
    container.querySelector('app-tool-call-card'),
    'no card for the stored update_plan',
  ).toBeNull();

  await typeAndSend(null, 'dalej');
  handlers.tool!({
    sessionId: 's1',
    callId: 'c2',
    name: 'update_plan',
    status: 'done',
    step: 2,
    maxSteps: 0,
    arguments: JSON.stringify({
      items: [
        { text: 'Krok A', status: 'done' },
        { text: 'Krok B', status: 'in_progress' },
      ],
    }),
  } as AgentToolPayload);
  await waitFor(() =>
    expect(screen.getByRole('region', { name: 'Plan agenta' }).textContent).toContain('1 z 2'),
  );
  expect(container.querySelector('app-tool-call-card'), 'no live card either').toBeNull();

  handlers.done?.(done('s1', 'Zrobione'));
  await waitFor(() => expect(screen.queryByRole('region', { name: 'Plan agenta' })).toBeNull());
});

const ASSISTANTS = [
  { id: 'tr', name: 'Tłumacz', prompt: 'Tłumacz.', model: '', agent: false },
  { id: 'rev', name: 'Recenzent kodu', prompt: 'Recenzuj.', model: 'Qwen3-Coder-30B', agent: true },
];

test('asystent w menu trybu: wybór przełącza rozmowę na model i tryb asystenta', async () => {
  const { tauri } = mockTauri();
  const picked: [string, string | null][] = [];
  tauri.setSessionAssistant = (sessionId: string, assistant: string | null) => {
    picked.push([sessionId, assistant]);
    return Promise.resolve({
      id: sessionId,
      title: 'R',
      assistant,
      model: 'Qwen3-Coder-30B',
      agent: true,
    } as never);
  };
  const state = makeState({ sessionId: 's1', model: 'm' });
  state.setSettings({ assistants: ASSISTANTS } as unknown as AppSettings);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  const chip = await openModes();
  screen.getByRole('button', { name: /^asystent/i }).click();
  (await screen.findByRole('radio', { name: /recenzent kodu.*Qwen3-Coder-30B · agent/i })).click();
  await waitFor(() => expect(picked).toEqual([['s1', 'rev']]));
  await waitFor(() => expect(chip.textContent).toContain('Recenzent kodu'));
  expect(state.model()).toBe('Qwen3-Coder-30B');
  expect(state.sessionAgent()).toBe(true);
  expect(state.sessionAssistant()).toBe('rev');
});

test('asystenta nie ma w menu, dopóki żaden nie jest zapisany; „Zarządzaj asystentami…” otwiera ustawienia', async () => {
  const { tauri } = mockTauri();
  const navigate = vi.fn(() => Promise.resolve(true));
  const state = makeState({ sessionId: 's1', model: 'm' });
  state.setSettings({ assistants: [] } as unknown as AppSettings);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
      { provide: Router, useValue: { navigate } },
    ],
  });
  await openModes();
  expect(screen.queryByRole('button', { name: /^asystent/i })).toBeNull();
  state.setSettings({ assistants: ASSISTANTS } as unknown as AppSettings);
  (await screen.findByRole('button', { name: /^asystent/i })).click();
  (await screen.findByRole('button', { name: 'Zarządzaj asystentami…' })).click();
  expect(state.settingsSection()).toBe('assistants');
});

test('asystent wybrany w nowej rozmowie: model i tryb od razu, zapisany z sesją przy pierwszej wiadomości', async () => {
  const { tauri } = mockTauri();
  const picked: [string, string | null][] = [];
  tauri.createSession = (title: string) => Promise.resolve({ id: 'new', title } as never);
  tauri.setSessionAgent = () => Promise.resolve();
  tauri.setSessionAssistant = (sessionId: string, assistant: string | null) => {
    picked.push([sessionId, assistant]);
    return Promise.resolve({
      id: sessionId,
      title: 'R',
      assistant,
      model: 'Qwen3-Coder-30B',
      agent: true,
    } as never);
  };
  const state = makeState({ sessionId: null, model: 'm' });
  state.setSettings({ assistants: ASSISTANTS } as unknown as AppSettings);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await openModes();
  screen.getByRole('button', { name: /^asystent/i }).click();
  (await screen.findByRole('radio', { name: /recenzent kodu/i })).click();
  await waitFor(() => expect(state.model()).toBe('Qwen3-Coder-30B'));
  expect(state.sessionAgent()).toBe(true);
  expect(picked).toEqual([]);
  await typeAndSend(document as unknown, 'Sprawdź ten kod');
  await waitFor(() => expect(picked).toEqual([['new', 'rev']]));
});

test('tryb autonomiczny: ryzykowny, włącza się po potwierdzeniu, ostrzega pod polem i wyklucza „Tylko odczyt”', async () => {
  const { tauri } = mockTauri();
  const saved: string[] = [];
  tauri.setSessionAutonomous = (sessionId: string, on: boolean) => {
    saved.push(`${sessionId} auto ${on}`);
    return Promise.resolve();
  };
  tauri.setSessionReadOnly = (sessionId: string, on: boolean) => {
    saved.push(`${sessionId} ro ${on}`);
    return Promise.resolve();
  };
  const state = makeState({ sessionId: 's1', model: 'm', agent: true });
  state.sessionReadOnly.set(true);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  const chip = await openModes();
  expect(isChosen(/tylko odczyt/i)).toBe(true);

  // turning it on asks first; "Anuluj" leaves everything as it was
  choice(/pełny dostęp/i).click();
  const dialog = await screen.findByRole('dialog', { name: /włączyć pełny dostęp/i });
  expect(dialog.textContent).toMatch(/bez pytania|bez pytania o zgodę/i);
  screen.getByRole('button', { name: /anuluj/i }).click();
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  expect(saved).toEqual([]);

  await openModes();
  choice(/pełny dostęp/i).click();
  (await screen.findByRole('button', { name: /^włącz$/i })).click();
  await waitFor(() => expect(chip.textContent).toContain('Pełny dostęp'));
  expect(saved).toEqual(['s1 auto true']);
  expect(state.sessionAutonomous()).toBe(true);
  expect(state.sessionReadOnly(), 'the two modes exclude each other').toBe(false);
  // in the bar between attach and send, not a strip of its own across the card
  expect(document.querySelector('.composer-bar > .risk-note')?.textContent).toMatch(
    /bez pytania|bez pytania o zgodę/i,
  );

  // leaving it needs no confirmation
  await openModes();
  choice(/tylko odczyt/i).click();
  await waitFor(() => expect(isChosen(/tylko odczyt/i)).toBe(true));
  expect(document.querySelector('.risk-note')).toBeNull();
  expect(saved.slice(1)).toEqual(['s1 auto false', 's1 ro true']);
});

test('autonomiczny → czat → agent: po powrocie agent znów pyta o zgodę', async () => {
  const { tauri } = mockTauri();
  tauri.setSessionAutonomous = () => Promise.resolve();
  tauri.setSessionAgent = () => Promise.resolve();
  const state = makeState({ sessionId: 's1', model: 'm', agent: true });
  state.sessionAutonomous.set(true);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await openModes();
  choice(/^czat/i).click();
  await waitFor(() => expect(isChosen(/^czat/i)).toBe(true));
  choice(/^agent/i).click();
  await waitFor(() => expect(isChosen(/^agent/i)).toBe(true));
  expect(state.sessionAutonomous()).toBe(false);
});

test('„Tylko odczyt” włącza agenta i zapisuje tryb sesji; w nowej rozmowie trafia do sesji z pierwszą wiadomością', async () => {
  const { tauri } = mockTauri();
  const saved: [string, boolean][] = [];
  tauri.setSessionReadOnly = (sessionId: string, on: boolean) => {
    saved.push([sessionId, on]);
    return Promise.resolve();
  };
  tauri.setSessionAgent = () => Promise.resolve();
  tauri.createSession = (title: string) => Promise.resolve({ id: 'new', title } as never);
  const state = makeState({ sessionId: null, model: 'm', agent: false });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await openModes();
  choice(/tylko odczyt/i).click();
  await waitFor(() => expect(isChosen(/tylko odczyt/i)).toBe(true));
  expect(state.sessionAgent()).toBe(true);
  expect(state.sessionReadOnly()).toBe(true);
  expect(saved, 'no session yet').toEqual([]);
  await typeAndSend(document as unknown, 'Przejrzyj kod');
  await waitFor(() => expect(saved).toEqual([['new', true]]));
  choice(/^agent/i).click();
  await waitFor(() =>
    expect(saved).toEqual([
      ['new', true],
      ['new', false],
    ]),
  );
});

test('Ctrl+F (AppState.findRequest) otwiera szukanie w rozmowie; Esc zamyka je zamiast przerywać odpowiedź', async () => {
  const { tauri, cancels } = mockTauri();
  tauri.getMessages = () =>
    Promise.resolve([
      msg(1, 'user', 'Jak postawić kontener?'),
      msg(2, 'assistant', 'W **kontenerze** najprościej.'),
    ]);
  const state = makeState({ sessionId: 's1', model: 'qwen' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await screen.findByText('Jak postawić kontener?');
  expect(screen.queryByRole('searchbox', { name: 'Szukaj w rozmowie' })).toBeNull();
  state.requestFind();
  const box = (await screen.findByRole('searchbox', {
    name: 'Szukaj w rozmowie',
  })) as HTMLInputElement;
  await waitFor(() => expect(document.activeElement).toBe(box));
  box.value = 'kontener';
  box.dispatchEvent(new Event('input'));
  await waitFor(() => expect(screen.getByRole('status').textContent?.trim()).toBe('1 z 2'));

  await typeAndSend(document as unknown, 'Pytanie');
  await screen.findByRole('button', { name: /zatrzymaj/i });
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
  await waitFor(() =>
    expect(screen.queryByRole('searchbox', { name: 'Szukaj w rozmowie' })).toBeNull(),
  );
  expect(cancels, 'the first Esc closes the search').toEqual([]);
});

test('zmiana rozmowy zamyka szukanie', async () => {
  const { tauri } = mockTauri();
  tauri.getMessages = () => Promise.resolve([msg(1, 'user', 'Cześć')]);
  const state = makeState({ sessionId: 's1', model: 'qwen' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await screen.findByText('Cześć');
  state.requestFind();
  await screen.findByRole('searchbox', { name: 'Szukaj w rozmowie' });
  state.setSessionId('s2');
  await waitFor(() =>
    expect(screen.queryByRole('searchbox', { name: 'Szukaj w rozmowie' })).toBeNull(),
  );
});

test('szybkie pytanie (state.quickAsk): aktywny czat zakłada nową rozmowę i wysyła pytanie', async () => {
  const { tauri, calls } = mockTauri();
  tauri.createSession = (title: string) =>
    Promise.resolve({ id: 'q1', title, createdAt: 1, updatedAt: 1, projectDir: null });
  const state = makeState({ sessionId: 'old', model: 'm' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  state.askQuick('Ile to 2+2?');
  await waitFor(() =>
    expect(calls).toEqual([
      expect.objectContaining({ sessionId: 'q1', message: 'Ile to 2+2?', model: 'm' }),
    ]),
  );
  expect(state.sessionId()).toBe('q1');
  expect(state.quickAsk()).toBeNull();
  expect(await screen.findByText('Ile to 2+2?')).toBeTruthy();
});

test('szybkie pytanie nie trafia do panelu obok, który nie jest aktywny', async () => {
  const { tauri, calls } = mockTauri();
  const state = makeState({ sessionId: 'old', model: 'm' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
      { provide: PANE_FOCUSED, useValue: signal(false) },
    ],
  });
  state.askQuick('Ile to 2+2?');
  await new Promise((r) => setTimeout(r, 50));
  expect(calls).toEqual([]);
  expect(state.quickAsk()?.text).toBe('Ile to 2+2?');
});

test('zamiast samych kropek: status „Model przetwarza pytanie”, a w agencie po read_file „Model analizuje plik …”', async () => {
  const { tauri, handlers } = mockTauri();
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm', agent: true }) },
    ],
  });
  await typeAndSend(document as unknown, 'Przeczytaj main.rs');
  expect(await screen.findByText(/^Model przetwarza pytanie/)).toBeTruthy();
  handlers.tool!({
    sessionId: 's1',
    callId: 'c1',
    name: 'read_file',
    arguments: JSON.stringify({ path: 'D:/repo/main.rs' }),
    status: 'done',
    reason: null,
    output: 'fn main() {}',
    durationMs: 3,
    step: 1,
    maxSteps: 0,
    preview: null,
  });
  expect(await screen.findByText(/^Model analizuje plik „main\.rs”/)).toBeTruthy();
  handlers.chunk!({ sessionId: 's1', delta: 'Plik zawiera' });
  await waitFor(() => expect(screen.queryByText(/^Model analizuje plik/)).toBeNull());
});

test('podzadanie: karta na żywo z postępem rozmowy B, „Otwórz obok” i „Zatrzymaj” (tylko B); w historii karta z wynikiem', async () => {
  const { tauri, handlers, cancels } = mockTauri();
  const state = makeState({ sessionId: 'a', model: 'qwen', agent: true });
  const opened: string[] = [];
  state.openBeside = (s) => opened.push(s.id);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await typeAndSend(document as unknown, 'Przejrzyj testy');
  const args = JSON.stringify({ task: 'Przejrzyj testy w src/orders', title: 'Przegląd testów' });
  const base = {
    sessionId: 'a',
    callId: 'c1',
    name: 'delegate_task',
    arguments: args,
    reason: null,
    step: 1,
    maxSteps: 0,
    preview: null,
  };
  handlers.tool!({ ...base, status: 'running', output: null, durationMs: null });
  const card = await screen.findByRole('group', { name: 'Podzadanie: Przegląd testów' });
  expect(card.textContent).toContain('uruchamianie…');
  state.trackSubtask({
    sessionId: 'a',
    callId: 'c1',
    childId: 'b',
    title: 'Podzadanie: Przegląd testów',
    status: 'running',
    step: 3,
    tool: 'read_file',
  });
  await waitFor(() => expect(card.textContent).toContain('krok 3 · read_file'));
  (await screen.findByRole('button', { name: 'Otwórz obok' })).click();
  expect(opened).toEqual(['b']);
  screen.getByRole('button', { name: 'Zatrzymaj podzadanie' }).click();
  expect(cancels).toEqual(['b']);
  state.trackSubtask({
    sessionId: 'a',
    callId: 'c1',
    childId: 'b',
    title: 'Podzadanie: Przegląd testów',
    status: 'pending',
    step: 4,
    tool: 'edit_file',
  });
  expect(await screen.findByRole('button', { name: 'Otwórz obok i zdecyduj' })).toBeTruthy();
});

test('podzadanie z historii: karta „gotowe” z wynikiem; rozmowę B znajduje lista sesji', async () => {
  const { tauri } = mockTauri();
  const call = {
    ...msg(2, 'assistant', ''),
    toolCalls: JSON.stringify([
      {
        id: 'c1',
        type: 'function',
        function: {
          name: 'delegate_task',
          arguments: '{"task":"Przejrzyj testy","title":"Testy"}',
        },
      },
    ]),
  };
  const result = {
    ...msg(3, 'tool', 'Wynik podzadania „Testy”:\n\nBrakuje 3 przypadków.'),
    toolCallId: 'c1',
    toolName: 'delegate_task',
  };
  tauri.getMessages = () =>
    Promise.resolve([msg(1, 'user', 'Przejrzyj'), call, result, msg(4, 'assistant', 'Gotowe.')]);
  const state = makeState({ sessionId: 'a', model: 'qwen', agent: true });
  state.sessionList.set([
    {
      id: 'b',
      title: 'Podzadanie: Testy',
      createdAt: 1,
      updatedAt: 1,
      projectDir: null,
      parentId: 'a',
      parentCallId: 'c1',
    },
  ]);
  const opened: string[] = [];
  state.openBeside = (s) => opened.push(s.id);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  const card = await screen.findByRole('group', { name: 'Podzadanie: Testy' });
  expect(card.querySelector('.badge')?.textContent?.trim()).toBe('gotowe');
  expect(card.textContent).toContain('Wynik');
  screen.getByRole('button', { name: 'Otwórz rozmowę' }).click();
  expect(opened).toEqual(['b']);
});

test('panel z rozmową podzadania, które pracuje, śledzi ją na żywo i wczytuje po zakończeniu', async () => {
  const { tauri, handlers } = mockTauri();
  let loads = 0;
  tauri.getMessages = () => {
    loads++;
    return Promise.resolve(
      loads === 1
        ? [msg(1, 'user', 'Przejrzyj testy')]
        : [msg(1, 'user', 'Przejrzyj testy'), msg(2, 'assistant', 'Brakuje 3.')],
    );
  };
  const state = makeState({ sessionId: 'b', model: 'qwen', agent: true });
  state.subtasks.set({
    b: {
      sessionId: 'a',
      callId: 'c1',
      childId: 'b',
      title: 'Podzadanie: testy',
      status: 'running',
      step: 1,
      tool: 'read_file',
    },
  });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  expect(await screen.findByRole('button', { name: /zatrzymaj/i })).toBeTruthy();
  handlers.chunk!({ sessionId: 'b', delta: 'Czytam pliki' });
  expect(await screen.findByText(/Czytam pliki/)).toBeTruthy();
  handlers.done!({
    sessionId: 'b',
    fullText: 'Brakuje 3.',
    cancelled: false,
    reasoning: null,
    reasoningMs: null,
    stats: null,
  });
  expect(await screen.findByText('Brakuje 3.')).toBeTruthy();
});

test('szkic (tekst i pliki) należy do rozmowy: nie przechodzi do innej, wraca po powrocie', async () => {
  const { tauri, calls } = attachTauri();
  const state = makeState({ sessionId: 's1', model: 'm' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  const input = (await screen.findByPlaceholderText(/napi/i)) as HTMLTextAreaElement;
  input.value = 'porównaj fakturę';
  input.dispatchEvent(new Event('input'));
  await attachDuringReply('faktura.png');

  state.setSessionId('s2');
  await waitFor(() => expect(input.value).toBe(''));
  expect(document.querySelector('.chat-composer app-attachment-chip')).toBeNull();

  state.setSessionId('s1');
  await waitFor(() => expect(input.value).toBe('porównaj fakturę'));
  expect(document.querySelector('.chat-composer app-attachment-chip')?.textContent).toContain(
    'faktura.png',
  );
  expect(calls.length).toBe(0);
});

test('nowa rozmowa powstała przy wysyłce zabiera szkic ze sobą (tekst i pliki idą w wiadomości)', async () => {
  const { tauri, calls } = attachTauri();
  tauri.createSession = (title: string) =>
    Promise.resolve({ id: 'nowa', title, createdAt: 1, updatedAt: 1 } as never);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: null, model: 'm' }) },
    ],
  });
  const input = (await screen.findByPlaceholderText(/napi/i)) as HTMLTextAreaElement;
  input.value = 'co na zdjęciu?';
  input.dispatchEvent(new Event('input'));
  await attachDuringReply('foto.png');
  (screen.getByRole('button', { name: /wyślij/i }) as HTMLButtonElement).click();
  await waitFor(() => expect(calls.length).toBe(1));
  const req = calls[0] as { sessionId: string; message: string; attachments?: { name: string }[] };
  expect(req).toMatchObject({ sessionId: 'nowa', message: 'co na zdjęciu?' });
  expect(req.attachments?.map((a) => a.name)).toEqual(['foto.png']);
});

test('czat zgłasza swoje odpowiedzi w toku do listy sesji (AppState.replying) i zdejmuje je po końcu', async () => {
  const { tauri, handlers } = mockTauri();
  const state = makeState({ sessionId: 's1', model: 'qwen' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await typeAndSend(document as unknown, 'Pytanie');
  await waitFor(() => expect([...state.replying()]).toEqual(['s1']));
  state.setSessionId('s2');
  await typeAndSend(document as unknown, 'Drugie');
  await waitFor(() => expect([...state.replying()].sort()).toEqual(['s1', 's2']));
  handlers.done?.(done('s1', 'Odp'));
  await waitFor(() => expect([...state.replying()]).toEqual(['s2']));
  handlers.err?.({ sessionId: 's2', message: 'serwer padł' });
  await waitFor(() => expect([...state.replying()]).toEqual([]));
});

test('zamknięty panel zdejmuje znaczniki swoich odpowiedzi z listy sesji', async () => {
  const { tauri } = mockTauri();
  const state = makeState({ sessionId: 's1', model: 'qwen' });
  const { fixture } = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await typeAndSend(document as unknown, 'Pytanie');
  await waitFor(() => expect([...state.replying()]).toEqual(['s1']));
  fixture.destroy();
  expect([...state.replying()]).toEqual([]);
});

test('odpowiedź agenta w toku zachowuje kolejność: rozumowanie, narzędzie, dalsze rozumowanie', async () => {
  const { tauri, handlers } = mockTauri();
  const { container } = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen', agent: true }) },
    ],
  });
  await typeAndSend(document as unknown, 'Znajdź dokumentację');
  handlers.reasoning!({ sessionId: 's1', delta: 'Najpierw poszukam w sieci.' });
  handlers.tool!({
    sessionId: 's1',
    callId: 'c1',
    name: 'web_search',
    arguments: '{"query":"blender mcp"}',
    status: 'running',
    reason: null,
    output: null,
    durationMs: null,
    step: 1,
    maxSteps: 0,
    preview: null,
  });
  handlers.reasoning!({ sessionId: 's1', delta: 'Wyniki są słabe, czytam stronę.' });
  await waitFor(() =>
    expect(container.querySelectorAll('.msg.live app-reasoning-block')).toHaveLength(2),
  );
  const order = [
    ...container.querySelectorAll('.msg.live app-reasoning-block, .msg.live app-tool-call-card'),
  ].map((el) => el.tagName.toLowerCase());
  expect(order).toEqual(['app-reasoning-block', 'app-tool-call-card', 'app-reasoning-block']);
});

test('powrót do rozmowy z agentem w toku odtwarza kolejność: rozumowanie, narzędzie, rozumowanie', async () => {
  const { tauri, handlers } = mockTauri();
  const state = makeState({ sessionId: 'a', model: 'qwen', agent: true });
  const { container } = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await typeAndSend(document as unknown, 'Znajdź dokumentację');
  const card = {
    sessionId: 'a',
    callId: 'c1',
    name: 'web_search',
    arguments: '{"query":"x"}',
    status: 'done',
    reason: null,
    output: 'wyniki',
    durationMs: 5,
    step: 1,
    maxSteps: 0,
    preview: null,
  };
  // The user is elsewhere while A thinks, searches and thinks again…
  state.setSessionId('b');
  handlers.reasoning!({ sessionId: 'a', delta: 'Najpierw szukam.' });
  handlers.tool!(card);
  handlers.reasoning!({ sessionId: 'a', delta: 'Teraz czytam wyniki.' });
  tauri.liveToolCalls = vi.fn(() => Promise.resolve([card]));
  // …and comes back.
  state.setSessionId('a');
  await waitFor(() =>
    expect(container.querySelectorAll('.msg.live app-reasoning-block')).toHaveLength(2),
  );
  const order = [
    ...container.querySelectorAll('.msg.live app-reasoning-block, .msg.live app-tool-call-card'),
  ].map((el) => el.tagName.toLowerCase());
  expect(order).toEqual(['app-reasoning-block', 'app-tool-call-card', 'app-reasoning-block']);
});

test('błąd w trakcie pracy agenta: zapisane kroki i pasek plików zostają, baner ma „Ponów”', async () => {
  const { tauri, handlers, agentCalls } = mockTauri();
  const question = msg(1, 'user', 'Zmień plik');
  const step: Message = {
    ...msg(2, 'assistant', ''),
    toolCalls: JSON.stringify([
      { id: 'c1', type: 'function', function: { name: 'write_file', arguments: '{}' } },
    ]),
    checkpoint: { id: 'cp1', files: ['D:/a.txt'], restored: false },
  };
  const result: Message = {
    ...msg(3, 'tool', 'Zapisano'),
    toolCallId: 'c1',
    toolName: 'write_file',
  };
  let stored: Message[] = [];
  tauri.getMessages = () => Promise.resolve(stored);
  tauri.rewindSession = vi.fn(() => Promise.resolve());
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      {
        provide: AppState,
        useValue: makeState({ sessionId: 's1', model: 'qwen', agent: true }),
      },
    ],
  });
  await typeAndSend(document as unknown, 'Zmień plik');
  await waitFor(() => expect(agentCalls).toHaveLength(1));
  stored = [question, step, result];
  handlers.err?.({ sessionId: 's1', message: 'Serwer odpowiedział błędem 500' });

  expect(await screen.findByText('1 plik zmieniony')).toBeTruthy();
  expect((await screen.findByRole('alert')).textContent).toContain('błędem 500');
  (await screen.findByRole('button', { name: 'Ponów' })).click();
  await waitFor(() => expect(tauri.rewindSession).toHaveBeenCalledWith('s1', 1, null));
  await waitFor(() => expect(agentCalls).toHaveLength(2));
  expect(screen.queryByRole('alert')).toBeNull();
});

test('wczytana z opóźnieniem historia nie trafia do rozmowy otwartej w międzyczasie', async () => {
  const { tauri } = mockTauri();
  let late: (m: Message[]) => void = () => {};
  tauri.getMessages = (id: string) =>
    id === 's1'
      ? new Promise<Message[]>((r) => (late = r))
      : Promise.resolve([msg(5, 'user', 'druga rozmowa')]);
  const state = makeState({ sessionId: 's1', model: 'qwen' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  state.setSessionId('s2');
  await screen.findByText('druga rozmowa');
  late([msg(1, 'user', 'pierwsza rozmowa')]);
  await new Promise((r) => setTimeout(r, 30));
  expect(screen.queryByText('pierwsza rozmowa')).toBeNull();
  expect(screen.getByText('druga rozmowa')).toBeTruthy();
});

test('niewysłany tekst wraca po ponownym uruchomieniu okna, a po wysłaniu znika', async () => {
  const open = async () => {
    const { tauri, calls } = mockTauri();
    const { fixture } = await render(ChatComponent, {
      providers: [
        { provide: TauriService, useValue: tauri },
        { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen' }) },
      ],
    });
    const input = (await screen.findByPlaceholderText(/napi/i)) as HTMLTextAreaElement;
    return { fixture, input, calls };
  };
  const first = await open();
  first.input.value = 'niedokończona myśl';
  first.input.dispatchEvent(new Event('input'));
  first.fixture.destroy();
  TestBed.resetTestingModule();

  const second = await open();
  await waitFor(() => expect(second.input.value).toBe('niedokończona myśl'));
  (await screen.findByRole('button', { name: /wyślij/i })).click();
  await waitFor(() => expect(second.calls).toHaveLength(1));
  second.fixture.destroy();
  TestBed.resetTestingModule();

  const third = await open();
  expect(third.input.value).toBe('');
});

/** Right click on an element: the labels offered and a way to pick one. */
function rightClick(el: Element) {
  const menu = TestBed.inject(ContextMenuService);
  el.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true }));
  const entries = (menu.menu()?.entries ?? []).filter((e) => e !== null);
  return {
    labels: entries.map((e) => e.label),
    pick: (label: string) => menu.close(entries.find((e) => e.label === label)),
  };
}

test('prawy klik na wiadomości: akcje jej przycisków; w trakcie odpowiedzi tylko bezpieczne', async () => {
  const { tauri } = mockTauri();
  tauri.getMessages = () =>
    Promise.resolve([
      msg(1, 'user', 'pytanie'),
      msg(2, 'assistant', 'starsza'),
      msg(3, 'user', 'drugie'),
      msg(4, 'assistant', 'ostatnia'),
    ]);
  const { fixture } = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  const at = async (text: string) => (await screen.findByText(text)).closest('.msg')!;
  fixture.componentInstance.speech.voices.set([{ lang: 'pl' } as never]);
  expect(rightClick(await at('starsza')).labels).toEqual([
    'Kopiuj wiadomość',
    'Czytaj na głos',
    'Rozgałęź rozmowę',
    'Pokaż zapytanie',
  ]);
  expect(rightClick(await at('ostatnia')).labels).toContain('Ponów odpowiedź');
  const own = rightClick(await at('pytanie'));
  expect(own.labels).toEqual(['Kopiuj wiadomość', 'Edytuj']);
  own.pick('Edytuj');
  expect(fixture.componentInstance.editingId()).toBe(1);
  fixture.componentInstance.cancelEdit();
  fixture.detectChanges();
  await typeAndSend(fixture, 'trzecie');
  await waitFor(() => expect(fixture.componentInstance.busyHere()).toBe(true));
  expect(rightClick(await at('ostatnia')).labels).toEqual([
    'Kopiuj wiadomość',
    'Czytaj na głos',
    'Pokaż zapytanie',
  ]);
});

test('prawy klik na folderze i gałęzi: terminal, Eksplorator, kopiowanie', async () => {
  const { tauri } = mockTauri();
  const done: string[] = [];
  tauri.openTerminal = (dir) => {
    done.push(`terminal ${dir}`);
    return Promise.resolve();
  };
  tauri.gitBranches = () =>
    Promise.resolve({
      current: 'main',
      detached: false,
      local: ['main', 'nowa'],
      remote: [],
      copyOf: null,
    });
  const state = makeState({ sessionId: 's1', model: 'm' });
  state.setFolders(['D:/repo', 'D:/api']);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  const chip = await screen.findByRole('button', { name: /foldery projektu/i });
  const menu = rightClick(chip);
  expect(menu.labels).toEqual([
    'Otwórz w Eksploratorze',
    'Otwórz terminal',
    'Kopiuj nazwę',
    'Kopiuj pełną ścieżkę',
    'Usuń z rozmowy',
  ]);
  menu.pick('Otwórz terminal');
  chip.click();
  rightClick(await screen.findByText('D:/api')).pick('Otwórz terminal');
  expect(done).toEqual(['terminal D:/repo', 'terminal D:/api']);
  const branch = await screen.findByRole('button', { name: /main/ });
  expect(rightClick(branch).labels).toEqual(['Kopiuj nazwę gałęzi']);
});

test('baza wiedzy wybrana w nowym czacie zapisuje się z pierwszą wiadomością; widać użyte pliki', async () => {
  const { tauri } = mockTauri();
  const kadry: KnowledgeBase = {
    id: 'kb',
    name: 'Kadry',
    sources: ['D:/Kadry'],
    docs: 2,
    chars: 10,
    problems: [],
    checkedAt: null,
    refreshError: null,
    away: [],
    refreshing: false,
  };
  tauri.knowledgeBases = () => Promise.resolve([kadry]);
  tauri.createSession = (title: string) => Promise.resolve({ id: 'new', title } as never);
  const saved: unknown[] = [];
  tauri.setSessionKnowledge = (id: string, bases: string[]) => {
    saved.push([id, bases]);
    return Promise.resolve();
  };
  const asked: Message = {
    ...msg(1, 'user', 'Ile dni urlopu?'),
    contextFiles: [{ name: 'urlopy.md', parts: 2 }],
  };
  tauri.getMessages = () => Promise.resolve([asked]);
  const state = makeState({ sessionId: null, model: 'm' });
  const view = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  (await screen.findByRole('button', { name: /tryb/i })).click();
  (await screen.findByRole('button', { name: /^wiedza/i })).click();
  (await screen.findByRole('switch', { name: 'Kadry' })).click();
  expect(state.sessionKnowledge()).toEqual(['kb']);
  expect(saved, 'no session yet').toEqual([]);
  await typeAndSend(document as unknown, 'Ile dni urlopu?');
  await waitFor(() => expect(saved).toEqual([['new', ['kb']]]));
  state.setSessionId('inna');
  view.detectChanges();
  expect(await screen.findByText(/fragmenty z: urlopy\.md \(2\)/i)).toBeTruthy();
  // The fragments the model got can be read under the question.
  const asks: number[] = [];
  tauri.messageContext = (id: number) => {
    asks.push(id);
    return Promise.resolve('<fragment file="urlopy.md">26 dni urlopu</fragment>');
  };
  const show = screen.getByRole('button', { name: 'Pokaż użyte fragmenty' });
  expect(show.getAttribute('aria-expanded')).toBe('false');
  fireEvent.click(show);
  expect(await screen.findByText(/26 dni urlopu/)).toBeTruthy();
  expect(asks).toEqual([asked.id]);
  fireEvent.click(screen.getByRole('button', { name: 'Ukryj fragmenty' }));
  await waitFor(() => expect(screen.queryByText(/26 dni urlopu/)).toBeNull());
});

test('dyktowanie: mikrofon jest dopiero po podaniu serwera mowy, a tekst trafia tam, gdzie kursor', async () => {
  const { tauri } = mockTauri();
  const state = makeState({ sessionId: 's1', model: 'm' });
  const view = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  expect(screen.queryByRole('button', { name: 'Dyktuj' })).toBeNull();
  state.settings.update((s) => ({ ...s!, speechUrl: 'http://127.0.0.1:8000' }));
  expect(await screen.findByRole('button', { name: 'Dyktuj' })).toBeTruthy();
  const chat = view.fixture.componentInstance;
  const field = document.querySelector<HTMLTextAreaElement>('textarea.chat-input')!;
  chat.textInput.set('Dodaj proszę');
  view.detectChanges();
  field.value = 'Dodaj proszę';
  field.setSelectionRange(5, 5);
  chat.insertDictated('test');
  expect(chat.textInput()).toBe('Dodaj test proszę');
  expect(field.selectionStart).toBe(10);
});

test('odpowiedź można odsłuchać; Esc najpierw przestaje czytać', async () => {
  const { tauri } = mockTauri();
  tauri.getMessages = () =>
    Promise.resolve([msg(1, 'user', 'Cześć'), msg(2, 'assistant', 'Dzień **dobry**')]);
  const state = makeState({ sessionId: 's1', model: 'm' });
  const said: string[] = [];
  const speak = vi.spyOn(window.speechSynthesis, 'speak');
  speak.mockImplementation((u) => void said.push(u.text));
  const view = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  const chat = view.fixture.componentInstance;
  chat.speech.voices.set(
    window.speechSynthesis
      .getVoices()
      .slice(0, 1)
      .concat({ lang: 'xx' } as never),
  );
  speak.mockImplementation((u) => void said.push(u.text));
  const key = (await view.fixture.whenStable(), chat.chat.messages().at(-1)!);
  chat.speech.reading.set(String(key.id));
  expect(await screen.findByRole('button', { name: /przestań czytać/i })).toBeTruthy();
  chat.onEscape();
  (await screen.findByRole('button', { name: /czytaj na głos/i })).click();
  expect(said).toEqual(['Dzień dobry']);
  chat.speech.stop();
  speak.mockRestore();
});

test('zamknięcie panelu z kolejką: wiadomości wracają do szkicu tej rozmowy, nic nie ginie', async () => {
  localStorage.removeItem('lllm.drafts');
  const { tauri, calls } = mockTauri();
  const { fixture } = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  await typeAndSend(document as unknown, 'Pierwsze pytanie');
  await waitFor(() => expect(calls.length).toBe(1));
  await typeKey('kolejka-test');
  await waitFor(() => expect(screen.getAllByText(/w kolejce/i).length).toBe(1));
  fixture.destroy();
  expect(readDraft('s1')).toContain('kolejka-test');
});

test('powrót do rozmowy, której odpowiedź trwa (panel był zamknięty): Stop działa, koniec wczytuje historię', async () => {
  const { tauri, handlers, cancels } = mockTauri();
  let stored = [msg(1, 'user', 'pytanie')];
  tauri.getMessages = () => Promise.resolve(stored);
  tauri.replyRunning = () => Promise.resolve(true);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  const stop = await screen.findByRole('button', { name: /zatrzymaj/i });
  handlers.chunk?.({ sessionId: 's1', delta: 'dalszy tekst' });
  expect(await screen.findByText(/dalszy tekst/)).toBeTruthy();
  stop.click();
  await waitFor(() => expect(cancels).toEqual(['s1']));
  stored = [msg(1, 'user', 'pytanie'), msg(2, 'assistant', 'cała odpowiedź')];
  handlers.done?.(done('s1', 'cała odpowiedź'));
  expect(await screen.findByText('cała odpowiedź')).toBeTruthy();
  await waitFor(() => expect(screen.queryByRole('button', { name: /zatrzymaj/i })).toBeNull());
});

test('Stop, gdy odpowiedź już się skończyła (zdarzenie końca nie dotarło): panel wczytuje historię i nie czeka', async () => {
  const { tauri } = mockTauri();
  let stored = [msg(1, 'user', 'pytanie')];
  let running = true;
  tauri.getMessages = () => Promise.resolve(stored);
  tauri.replyRunning = () => Promise.resolve(running);
  tauri.cancelChat = () => Promise.resolve(false);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'm' }) },
    ],
  });
  const stop = await screen.findByRole('button', { name: /zatrzymaj/i });
  running = false;
  stored = [msg(1, 'user', 'pytanie'), msg(2, 'assistant', 'gotowa odpowiedź')];
  stop.click();
  expect(await screen.findByText('gotowa odpowiedź')).toBeTruthy();
  await waitFor(() => expect(screen.queryByRole('button', { name: /zatrzymaj/i })).toBeNull());
});

test('podwójne Enter przy pierwszej wiadomości nowej rozmowy tworzy jedną rozmowę i wysyła raz', async () => {
  const { tauri, calls } = mockTauri();
  let created = 0;
  let release: () => void = () => {};
  tauri.createSession = (title: string) => {
    created++;
    return new Promise((r) => {
      release = () => r({ id: 'nowa', title } as never);
    });
  };
  const { fixture } = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: null, model: 'm' }) },
    ],
  });
  const chat = fixture.componentInstance;
  chat.textInput.set('Cześć');
  const first = chat.send();
  const second = chat.send();
  release();
  await Promise.all([first, second]);
  await waitFor(() => expect(calls.length).toBe(1));
  expect(created).toBe(1);
});

test('„Pokazuj tekst w trakcie generowania” wyłączone: tekst pojawia się dopiero po zakończeniu, Stop działa', async () => {
  const { tauri, calls, handlers } = mockTauri();
  const st = makeState({ sessionId: 's1', model: 'm' });
  st.setSettings({ agentEnabled: false, stream: false } as AppSettings);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: st },
    ],
  });
  await typeAndSend(document as unknown, 'pytanie');
  await waitFor(() => expect(calls.length).toBe(1));
  handlers.chunk?.({ sessionId: 's1', delta: 'fragment w trakcie' });
  await new Promise((r) => setTimeout(r, 300));
  expect(screen.queryByText(/fragment w trakcie/)).toBeNull();
  expect(screen.getByRole('button', { name: /zatrzymaj/i })).toBeTruthy();
  handlers.done?.(done('s1', 'fragment w trakcie i reszta'));
  expect(await screen.findByText('fragment w trakcie i reszta')).toBeTruthy();
});

const withUsage = (id: number, content: string, prompt: number, completion: number) => ({
  ...msg(id, 'assistant', content),
  stats: {
    promptTokens: prompt,
    completionTokens: completion,
    firstTokenMs: null,
    genMs: null,
    hitLimit: false,
  },
});

test('licznik kontekstu idzie za krokami trwającej odpowiedzi agenta, a po Stop bez liczb mówi „≈”', async () => {
  const { tauri, handlers, agentCalls } = mockTauri();
  tauri.modelContext = () => Promise.resolve(100_000);
  let stored: Message[] = [msg(1, 'user', 'hej'), withUsage(2, 'cześć', 1000, 40)];
  tauri.getMessages = () => Promise.resolve(stored);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen', agent: true }) },
    ],
  });
  await screen.findByRole('button', { name: /1040 z 100\s000 tokenów/ });
  await typeAndSend(document as unknown, 'zrób coś długiego');
  await waitFor(() => expect(agentCalls.length).toBe(1));
  handlers.usage?.({ sessionId: 's1', promptTokens: 30_000, completionTokens: 50 });
  await screen.findByRole('button', { name: /30050 z 100\s000 tokenów/ });
  // Stopped before the server reported anything: the last count + an estimate of what came after.
  stored = [...stored, msg(3, 'user', 'zrób coś długiego'), msg(4, 'assistant', 'częś')];
  handlers.done?.(done('s1', 'częś', true));
  await screen.findByRole('button', { name: /szacunkowo/ });
});

test('po kompaktowaniu licznik od razu odejmuje streszczoną część', async () => {
  const { tauri } = mockTauri();
  tauri.modelContext = () => Promise.resolve(100_000);
  tauri.getMessages = () =>
    Promise.resolve([
      msg(1, 'user', 'a'.repeat(30_000)),
      msg(2, 'assistant', 'b'.repeat(30_000)),
      msg(3, 'user', 'pytanie'),
      withUsage(4, 'odp', 25_000, 40),
    ]);
  tauri.compactSession = () =>
    Promise.resolve({ upto: 2, text: 'krótko', createdAt: Date.now() + 1000 });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: makeState({ sessionId: 's1', model: 'qwen' }) },
    ],
  });
  await screen.findByRole('button', { name: /25040 z 100\s000 tokenów/ });
  await (screen.getByRole('button', { name: /25040 z/ }) as HTMLButtonElement).click();
  (await screen.findByRole('button', { name: /kompaktuj/i })).click();
  // 25 040 − 2 × 10 004 + 6 ≈ 5038
  await screen.findByRole('button', { name: /5038 z 100\s000 tokenów.*szacunkowo/ });
});

test('spóźniony rozmiar okna poprzedniego modelu nie nadpisuje bieżącego', async () => {
  const { tauri } = mockTauri();
  let late: (n: number) => void = () => {};
  tauri.modelContext = (model: string) =>
    model === 'stary' ? new Promise((r) => (late = r)) : Promise.resolve(200_000);
  tauri.getMessages = () => Promise.resolve([msg(1, 'user', 'hej'), withUsage(2, 'x', 1000, 0)]);
  const st = makeState({ sessionId: 's1', model: 'stary' });
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: st },
    ],
  });
  st.setModel('nowy');
  await screen.findByRole('button', { name: /1000 z 200\s000 tokenów/ });
  late(8192);
  await new Promise((r) => setTimeout(r, 50));
  expect(screen.getByRole('button', { name: /1000 z 200\s000 tokenów/ })).toBeTruthy();
});

const chatInFolder = (id: string, projectDir: string, inProject: boolean) => ({
  id,
  title: id,
  createdAt: 1,
  updatedAt: 1,
  projectDir,
  inProject,
});

test('nowa rozmowa w folderze z włączonym trybem proponuje go przyciskiem i sama nic nie włącza', async () => {
  const { tauri } = mockTauri();
  const state = makeState({ sessionId: null, agent: false });
  state.sessionList.set([chatInFolder('stara', 'D:\\Repo\\', true)]);
  state.setFolders(['d:/repo']);
  await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  const offer = await screen.findByRole('button', { name: 'Włącz tryb w projekcie' });
  expect(state.sessionInProject()).toBe(false);
  offer.click();
  await waitFor(() => expect(state.sessionInProject()).toBe(true));
  expect(state.sessionAutonomous()).toBe(false);
  await waitFor(() =>
    expect(screen.queryByRole('button', { name: 'Włącz tryb w projekcie' })).toBeNull(),
  );
  expect(document.activeElement?.tagName).toBe('TEXTAREA');
});

test('propozycji trybu nie ma dla innego folderu, po „Pełnym dostępie” ani w rozmowie z wiadomościami', async () => {
  const { tauri } = mockTauri();
  const state = makeState({ sessionId: null });
  state.sessionList.set([
    chatInFolder('gdzie-indziej', 'D:/Inne', true),
    { ...chatInFolder('pelny', 'D:/Repo', false), autonomous: true },
  ]);
  state.setFolders(['D:/Repo']);
  const view = await render(ChatComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  const offer = () => screen.queryByRole('button', { name: 'Włącz tryb w projekcie' });
  await view.fixture.whenStable();
  expect(offer()).toBeNull();
  state.sessionList.set([chatInFolder('stara', 'D:/Repo', true)]);
  await waitFor(() => expect(offer()).toBeTruthy());
  state.sessionReadOnly.set(true);
  await waitFor(() => expect(offer()).toBeNull());
  state.sessionReadOnly.set(false);
  state.setMessages([msg(1, 'user', 'hej')]);
  await waitFor(() => expect(offer()).toBeNull());
});
